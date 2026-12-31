mod common;

use common::*;
use dv_core::{DiffSpec, Repo};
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
    assert_eq!(info.base_ref().as_deref(), Some("refs/heads/main"));
    assert_eq!(
        info.branches,
        vec![Branch {
            name: "main".into(),
            rev: "main".into(),
            sha,
            time: 1_700_000_000,
            upstream: None,
            upstream_remote: None,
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
    assert_eq!(info.base_ref().as_deref(), Some("refs/heads/trunk"));
    let trunk = branch(&info, "trunk");
    assert_eq!(trunk.upstream.as_deref(), Some("origin/trunk"));
    assert_eq!((trunk.ahead_upstream, trunk.behind_upstream, trunk.upstream_gone), (0, 0, false));

    // Without a local trunk the base ref is the remote-tracking one.
    git(&c, &["checkout", "-q", "main"]);
    git(&c, &["branch", "-q", "-D", "trunk"]);
    let info = RepoInfo::load(&c).unwrap();
    assert_eq!(info.base.as_deref(), Some("trunk"));
    assert_eq!(info.base_ref().as_deref(), Some("refs/remotes/origin/trunk"));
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
    assert_eq!(info.base_ref().as_deref(), Some("refs/heads/main"));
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
    assert_eq!(info.base_ref().as_deref(), Some("refs/heads/master"));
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
    let cloned = repo::fetch_times(&repo, &RepoInfo::load(&c).unwrap());
    assert!(cloned.contains_key("origin"), "fetched with the clone");
    assert_eq!(repo::fetch(&repo, "origin").unwrap(), repo::Fetched { new: 0, updated: 1, pruned: 1, tags: 0 });
    assert!(repo::fetch_times(&repo, &RepoInfo::load(&c).unwrap())["origin"] >= cloned["origin"]);
    assert_eq!(repo::fetch(&repo, "origin").unwrap(), repo::Fetched::default(), "nothing new");
    assert_eq!(repo::resolve(&repo, "origin/topic").unwrap(), None, "pruned");

    let info = RepoInfo::load(&c).unwrap();
    assert_eq!(info.head, Head::Branch("feat".into()));
    assert_eq!(info.base.as_deref(), Some("main"));
    assert_eq!(info.base_ref().as_deref(), Some("refs/heads/main"));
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
    git(&r, &["tag", "-a", "-m", "Second", "v2.0.0", &old]);

    let mut refs = repo::list_refs(&Repo::new(&r)).unwrap();
    // It is of now, and at the commit it tags.
    let tagged = refs.remove(0);
    assert_eq!((tagged.name.as_str(), tagged.kind, tagged.commit), ("v2.0.0", RefKind::Tag, old));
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
    assert_eq!(refs[0], RefEntry { name: "feature".into(), kind: RefKind::Local, time: 1_700_000_500, commit: new });
}

/// With several remotes, each has the time of its own last fetch: `FETCH_HEAD` names the
/// remotes of the last one by URL, as git writes them there; the others have the time their
/// branches last changed, if known.
#[test]
fn each_remote_has_the_time_of_its_own_last_fetch() {
    let sb = Sandbox::new();
    let local = clone_with_local_tag(&sb);
    let fork = sb.init("fork.git");
    write(&fork, "b.txt", b"b\n");
    commit_all(&fork, "fork", 200);
    git(&local, &["remote", "add", "fork", "../fork.git/"]);
    // The same repository as origin, by another name.
    git(&local, &["config", &format!("url.{}/.insteadOf", sb.path.display()), "HERE:"]);
    git(&local, &["remote", "add", "alias", "HERE:remote"]);
    let info = RepoInfo::load(&local).unwrap();
    assert_eq!(info.remotes, ["alias", "fork", "origin"]);
    assert!(info.fetch_urls.contains(&("alias".to_owned(), sb.join("remote").display().to_string())), "{:?}", info.fetch_urls);
    let repo = Repo::new(&local);
    let times = || repo::fetch_times(&repo, &info);
    let fetch_head = local.join(".git/FETCH_HEAD");
    let at = |secs: u64| {
        let t = std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs);
        std::fs::File::options().write(true).open(&fetch_head).unwrap().set_modified(t).unwrap();
        t
    };
    let cloned = times()["origin"];
    assert!(!times().contains_key("fork"), "never fetched");

    git(&local, &["fetch", "-q", "fork"]);
    let t = at(2_000_000_000);
    assert_eq!((times()["fork"], times()["origin"]), (t, cloned));

    git(&local, &["fetch", "-q", "--all"]);
    let t = at(2_000_000_100);
    assert_eq!([times()["alias"], times()["fork"], times()["origin"]], [t; 3]);

    git(&local, &["fetch", "-q", "alias"]);
    let t = at(2_000_000_200);
    assert_eq!((times()["alias"], times()["origin"]), (t, t), "one URL");
    assert!(times()["fork"] < t, "its branch's reflog");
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
    // Only FETCH_HEAD says when.
    std::fs::remove_dir_all(local.join(".git/logs/refs/remotes")).unwrap();
    let times = || repo::fetch_times(&Repo::new(&wt), &RepoInfo::load(&wt).unwrap());
    assert!(times().is_empty());
    repo::fetch(&Repo::new(&wt), "origin").unwrap();
    assert!(times().contains_key("origin"));
}

#[test]
fn fetch_never_touches_local_branches_and_tags() {
    let sb = Sandbox::new();
    let local = clone_with_local_tag(&sb);
    git(&local, &["branch", "mine-too"]);
    git(&local, &["checkout", "-q", "-b", "work"]);
    let main = git(&local, &["rev-parse", "main"]);
    git(&sb.join("remote"), &["branch", "gone"]);
    git(&local, &["fetch", "-q", "origin", "+refs/heads/gone:refs/remotes/origin/gone"]);
    git(&sb.join("remote"), &["branch", "-D", "gone"]);
    git(&local, &["config", "--add", "remote.origin.fetch", "+refs/heads/*:refs/heads/*"]);
    git(&local, &["config", "--add", "remote.origin.fetch", "+refs/tags/*:refs/tags/*"]);
    write(&sb.join("remote"), "b.txt", b"b\n");
    let tip = commit_all(&sb.join("remote"), "two", 200);

    repo::fetch(&Repo::new(&local), "origin").unwrap();
    assert_eq!(git(&local, &["tag", "-l"]), "mine");
    assert_eq!(git(&local, &["branch", "--format=%(refname:short)"]), "main\nmine-too\nwork");
    assert_eq!(git(&local, &["rev-parse", "main"]), main);
    assert_eq!(git(&local, &["rev-parse", "origin/main"]), tip);
    assert!(repo::resolve(&Repo::new(&local), "origin/gone").unwrap().is_none(), "what the remote deleted is pruned");
}

#[test]
fn a_remote_that_only_writes_local_branches_is_not_fetched() {
    let sb = Sandbox::new();
    let local = clone_with_local_tag(&sb);
    git(&local, &["config", "remote.origin.fetch", "+refs/*:refs/*"]);
    let refs = git(&local, &["for-each-ref"]);
    assert!(repo::fetch(&Repo::new(&local), "origin").unwrap_err().to_string().contains("origin"));
    assert_eq!(git(&local, &["for-each-ref"]), refs);
}

#[test]
fn a_path_with_a_line_break() {
    let sb = Sandbox::new();
    let r = sb.init("two\nlines\n");
    write(&r, "a.txt", b"a\n");
    commit_all(&r, "init", 100);
    let info = RepoInfo::load(&r).unwrap();
    assert_eq!((info.root.as_path(), info.main_root.as_path()), (r.as_path(), r.as_path()));
    assert_eq!(Repo::new(&r).read_file(None, "a.txt").unwrap().as_deref(), Some(&b"a\n"[..]));
    git(&r, &["remote", "add", "origin", "https://example.com/x.git"]);
    let times = || repo::fetch_times(&Repo::new(&r), &RepoInfo::load(&r).unwrap());
    assert!(times().is_empty());
    write(&r, ".git/FETCH_HEAD", b"0000000000000000000000000000000000000000\t\tbranch 'main' of https://example.com/x\n");
    assert!(times().contains_key("origin"));
}

#[test]
fn a_base_branch_with_a_parenthesis_has_counts() {
    let sb = Sandbox::new();
    let r = sb.init("r");
    write(&r, "a.txt", b"a\n");
    commit_all(&r, "one", 100);
    git(&r, &["branch", "base(1)"]);
    git(&r, &["update-ref", "refs/remotes/origin/base(1)", "HEAD"]);
    git(&r, &["symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/base(1)"]);
    git(&r, &["remote", "add", "origin", "nowhere"]);
    git(&r, &["checkout", "-q", "-b", "feat"]);
    write(&r, "a.txt", b"b\n");
    commit_all(&r, "two", 200);
    let count = || {
        let info = RepoInfo::load(&r).unwrap();
        assert_eq!(info.base.as_deref(), Some("base(1)"));
        branch(&info, "feat").ahead_base
    };
    assert_eq!(count(), 1);
    git(&r, &["branch", "-D", "base(1)"]);
    assert_eq!(count(), 1, "against the remote's");
}

/// Not a test of its own: what the next one runs inside another repository's hook.
#[test]
fn reads_a_repository_for_the_next_test() {
    let Ok(path) = std::env::var("DV_TEST_REPO") else { return };
    let info = RepoInfo::load(std::path::Path::new(&path)).unwrap();
    assert_eq!(info.root.to_str(), Some(path.as_str()));
    assert_eq!(Repo::new(&path).read_file(None, "a.txt").unwrap().as_deref(), Some(&b"right\n"[..]));
    assert_eq!(Repo::new(&path).read_file(Some("HEAD"), "a.txt").unwrap().as_deref(), Some(&b"right\n"[..]));
}

#[test]
fn another_repositorys_environment_is_not_used() {
    let sb = Sandbox::new();
    let (r, other) = (sb.init("r"), sb.init("other"));
    for (repo, text) in [(&r, "right\n"), (&other, "wrong\n")] {
        write(repo, "a.txt", text.as_bytes());
        commit_all(repo, "init", 100);
    }
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "reads_a_repository_for_the_next_test"])
        .env("DV_TEST_REPO", &r)
        .env("GIT_DIR", other.join(".git"))
        .env("GIT_WORK_TREE", &other)
        .env("GIT_INDEX_FILE", other.join(".git/index"))
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
}

/// git lists the git directory as the main worktree of these, wherever that really is.
#[test]
fn the_main_worktree_seen_from_a_linked_one() {
    let sb = Sandbox::new();
    let lib = sb.init("lib");
    commit(&lib, "lib", 100);
    let sup = sb.init("super");
    git(&sup, &["submodule", "add", "-q", "../lib", "deps/lib"]);
    commit(&sup, "add lib", 200);
    let sub = sup.join("deps/lib");
    git(&sub, &["worktree", "add", "-q", "-b", "feat", sb.join("sub-feat").to_str().unwrap()]);
    let (from_main, linked) = (RepoInfo::load(&sub).unwrap(), RepoInfo::load(&sb.join("sub-feat")).unwrap());
    assert_eq!((linked.main_root.clone(), linked.name.as_str()), (sub.clone(), "lib"));
    assert_eq!(linked.worktrees, from_main.worktrees);
    assert_eq!(branch(&linked, "main").worktree, Some(sub));
    assert_eq!(linked.common_dir, from_main.common_dir);

    // Of a separate git directory, git doesn't record where its worktree is: none is named.
    let sep = sb.join("sep");
    git(&sb.path, &["init", "-q", "--separate-git-dir", "sep.git", "sep"]);
    commit(&sep, "x", 100);
    git(&sep, &["worktree", "add", "-q", "-b", "feat", "../sep-feat"]);
    let (from_main, linked) = (RepoInfo::load(&sep).unwrap(), RepoInfo::load(&sb.join("sep-feat")).unwrap());
    assert_eq!(from_main.main_root, sep);
    assert_eq!(from_main.worktrees.len(), 2);
    assert_eq!(linked.worktrees.iter().map(|w| (w.path.clone(), w.is_main)).collect::<Vec<_>>(), [(sb.join("sep-feat"), false)]);
    assert_eq!(branch(&linked, "main").worktree, None);
    assert_eq!(linked.common_dir, from_main.common_dir, "still the same repository");
}

/// In a clone without all its files, git downloads those it needs: only to show a diff.
#[test]
fn counting_changes_downloads_nothing() {
    let sb = Sandbox::new();
    let origin = sb.init("origin");
    git(&origin, &["config", "uploadpack.allowFilter", "true"]);
    let text = |from: u32| (from..from + 60).map(|i| format!("{i}\n")).collect::<String>();
    write(&origin, "f", text(100).as_bytes());
    commit_all(&origin, "one", 100);
    write(&origin, "f", text(110).as_bytes());
    commit_all(&origin, "two", 200);
    git(&sb.path, &["clone", "-q", "--filter=blob:none", &format!("file://{}", origin.display()), "part"]);
    let part = sb.join("part");
    let missing = || git(&part, &["rev-list", "--objects", "--all", "--missing=print"]).lines().filter(|l| l.starts_with('?')).count();
    // Whether `g` is the old `f` renamed, only the old content tells, which isn't there.
    git(&part, &["reset", "-q", "--soft", "HEAD~1"]);
    git(&part, &["mv", "f", "g"]);
    assert_eq!(missing(), 1);
    assert!(!repo::status(&part).unwrap().is_empty());
    RepoInfo::load(&part).unwrap();
    assert_eq!(missing(), 1);
}

/// `FETCH_HEAD`'s time set to `secs`.
fn fetched_at(fetch_head: &std::path::Path, secs: u64) -> std::time::SystemTime {
    let t = std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs);
    std::fs::File::options().write(true).open(fetch_head).unwrap().set_modified(t).unwrap();
    t
}

/// A push moves the remote's branches too: it isn't a fetch.
#[test]
fn a_push_isnt_a_fetch() {
    let sb = Sandbox::new();
    let local = clone_with_local_tag(&sb);
    let times = || repo::fetch_times(&Repo::new(&local), &RepoInfo::load(&local).unwrap());
    let cloned = times()["origin"];
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(&local)
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com", "push", "-q", "origin", "HEAD:refs/heads/pushed"])
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_COMMITTER_DATE", "@2100000000 +0000")
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(local.join(".git/logs/refs/remotes/origin/pushed").exists());
    assert_eq!(times()["origin"], cloned);
}

/// The last fetch of each worktree is known in the others.
#[test]
fn a_fetch_in_another_worktree_is_known() {
    let sb = Sandbox::new();
    let local = clone_with_local_tag(&sb);
    let fork = sb.init("fork.git");
    write(&fork, "b.txt", b"b\n");
    commit_all(&fork, "fork", 200);
    git(&local, &["remote", "add", "fork", "../fork.git/"]);
    git(&local, &["worktree", "add", "-q", "../wt"]);
    let wt = sb.join("wt");
    git(&local, &["fetch", "-q", "origin"]);
    git(&wt, &["fetch", "-q", "fork"]);
    // Only FETCH_HEAD says when.
    std::fs::remove_dir_all(local.join(".git/logs/refs/remotes")).unwrap();
    let origin = fetched_at(&local.join(".git/FETCH_HEAD"), 2_000_000_000);
    let fork = fetched_at(&local.join(".git/worktrees/wt/FETCH_HEAD"), 2_000_000_100);
    let times = repo::fetch_times(&Repo::new(&wt), &RepoInfo::load(&wt).unwrap());
    assert_eq!((times.get("origin"), times.get("fork")), (Some(&origin), Some(&fork)));
}

/// Another remote's branch moves while origin is fetched (fetched from a terminal, say): only
/// origin's are counted. The tags it brings are.
#[test]
fn a_fetch_counts_its_own_remotes_branches() {
    let sb = Sandbox::new();
    let local = clone_with_local_tag(&sb);
    let remote = sb.join("remote");
    write(&remote, "a.txt", b"changed\n");
    commit_all(&remote, "two", 300);
    git(&remote, &["tag", "v2"]);
    let hook = local.join(".git/hooks/reference-transaction");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    let script = "#!/bin/sh\n[ \"$1\" = committed ] || exit 0\ngrep -q ' refs/remotes/origin/' || exit 0\nexec git update-ref refs/remotes/fork/moved HEAD\n";
    std::fs::write(&hook, script).unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let fetched = repo::fetch(&Repo::new(&local), "origin").unwrap();
    assert_eq!(git(&local, &["for-each-ref", "--format=%(refname)", "refs/remotes/fork"]), "refs/remotes/fork/moved", "moved meanwhile");
    assert_eq!(fetched, repo::Fetched { new: 0, updated: 1, pruned: 0, tags: 1 });
}

/// Until a rebase ends its worktree is of the branch being rebased, as `git status` has it.
#[test]
fn a_rebase_is_still_of_its_branch() {
    let sb = Sandbox::new();
    let r = sb.init("proj");
    write(&r, "a.txt", b"a\n");
    commit_all(&r, "init", 1);
    git(&r, &["checkout", "-q", "-b", "work"]);
    write(&r, "a.txt", b"work\n");
    let tip = commit_all(&r, "work", 2);
    git(&r, &["checkout", "-q", "main"]);
    write(&r, "a.txt", b"main\n");
    commit_all(&r, "main", 3);
    git(&r, &["checkout", "-q", "work"]);
    let other = sb.join("other");
    git(&r, &["worktree", "add", "-q", "--detach", other.to_str().unwrap()]);
    for (how, begin) in [("--merge", "work"), ("--apply", "work"), ("--merge", &tip)] {
        git(&r, &["checkout", "-q", begin]);
        // It stops on a conflict.
        let out = std::process::Command::new("git").arg("-C").arg(&r).args(["-c", "user.name=t", "-c", "user.email=t@t", "rebase", how, "main"]).output().unwrap();
        assert!(!out.status.success());
        let (info, on) = (RepoInfo::load(&r).unwrap(), repo::worked_on(&Repo::new(&r)).unwrap());
        assert_eq!(repo::head_ref(&Repo::new(&r)).unwrap(), None);
        // As another worktree sees it too.
        let other = RepoInfo::load(&other).unwrap();
        assert_eq!((other.worktrees[0].head.clone(), other.rebasing), (info.head.clone(), false));
        if begin == "work" {
            assert_eq!((&info.head, on.as_deref(), info.rebasing), (&Head::Branch("work".into()), Some("refs/heads/work"), true), "{how}");
            assert_eq!(info.worktrees, other.worktrees);
            assert_eq!(branch(&info, "work").worktree.as_ref(), Some(&r));
        } else {
            assert!(matches!(info.head, Head::Detached(_)) && on.is_none() && !info.rebasing);
        }
        git(&r, &["rebase", "--abort"]);
    }
}

#[test]
fn what_a_status_leaves_out() {
    let sb = Sandbox::new();
    let r = sb.init("proj");
    write(&r, ".gitignore", b"out/\n*.log\n");
    write(&r, "out/kept.txt", b"a\n");
    git(&r, &["add", "-f", "out/kept.txt"]);
    commit_all(&r, "init", 1);
    for p in ["out/a.txt", "sub/out/b.txt", "c.log", "new/d.txt"] {
        write(&r, p, b"x\n");
    }
    git(&r, &["worktree", "add", "-q", "wt/inner", "-b", "inner"]);
    let (entries, out) = repo::status_and_left_out(&r).unwrap();
    assert_eq!(entries, repo::status(&r).unwrap());
    // A file of it that is tracked is not left out.
    let mut out: Vec<_> = out.iter().map(|p| p.strip_prefix(&r).unwrap().to_str().unwrap()).collect();
    out.sort_unstable();
    assert_eq!(out, ["c.log", "out/a.txt", "sub/out", "wt/inner"]);
    // Those that came since, or are gone again, are asked for by name.
    let ignored = |names: &[&str]| {
        let found = repo::ignored(&r, &names.iter().map(|n| r.join(n)).collect::<Vec<_>>()).unwrap();
        names.iter().map(|n| found.contains(&r.join(n))).collect::<Vec<_>>()
    };
    assert_eq!(ignored(&["d.log", "out/new", "a\nb.log", "sub/out/deep/x"]), [true; 4]);
    assert_eq!(ignored(&["d.log", "new/d.txt", "out/kept.txt"]), [true, false, false]);
    assert_eq!((ignored(&["d.txt"]), ignored(&[])), (vec![false], vec![]));
}

/// What a comparison is read from is another once anything in it may be.
#[test]
fn a_state_is_the_same_until_something_changes() {
    let sb = Sandbox::new();
    let r = sb.init("proj");
    write(&r, "a.txt", b"a\n");
    write(&r, "b.txt", b"b\n");
    commit_all(&r, "one", 1);
    write(&r, "a.txt", b"changed\n");
    let state = |spec: &DiffSpec| repo::State::read(&RepoInfo::load(&r).unwrap(), &repo::status(&r).unwrap(), spec);
    let spec = DiffSpec::working_tree("main", true);
    let mut was = state(&spec).unwrap();
    assert!(state(&spec).as_ref() == Some(&was) && was.holds());
    assert_ne!(state(&DiffSpec::working_tree("main", false)).as_ref(), Some(&was), "another comparison");
    let mut differs = |what: &str| {
        let now = state(&spec).unwrap();
        assert!(now != was && !was.holds(), "{what}");
        was = now;
        assert!(was.holds());
    };
    write(&r, "a.txt", b"CHANGED\n");
    differs("a file that was changed already, as long as before");
    write(&r, "b.txt", b"b too\n");
    differs("another file");
    write(&r, "new.txt", b"");
    differs("a new file");
    git(&r, &["add", "a.txt"]);
    differs("the index");
    git(&r, &["commit", "-q", "-m", "two"]);
    differs("a commit");
    git(&r, &["update-ref", "refs/remotes/origin/main", "HEAD~1"]);
    differs("a remote's branch");
    git(&r, &["config", "diff.algorithm", "patience"]);
    differs("a setting");
    std::fs::write(r.join(".git/info/attributes"), "*.txt -diff\n").unwrap();
    differs("an attribute");
    // Written again as it is in the last commit: it isn't uncommitted.
    let at = was.clone();
    write(&r, "a.txt", b"CHANGED\n");
    assert_eq!(state(&spec), Some(at));
    // A submodule can have other commits with nothing to see from here.
    let sub = sb.init("sub");
    write(&sub, "s.txt", b"s\n");
    commit_all(&sub, "s", 1);
    git(&r, &["-c", "protocol.file.allow=always", "submodule", "--quiet", "add", sub.to_str().unwrap(), "mod"]);
    assert_eq!(state(&spec), None);
}

/// Where the git directory is can be told without git.
#[test]
fn the_git_directory_of_each_worktree() {
    let sb = Sandbox::new();
    let r = sb.init("proj");
    write(&r, "a/b.txt", b"a\n");
    commit_all(&r, "one", 1);
    git(&r, &["worktree", "add", "-q", "-b", "wt", "../linked"]);
    let bare = sb.join("bare.git");
    git(&r, &["clone", "-q", "--bare", ".", bare.to_str().unwrap()]);
    git(&bare, &["worktree", "add", "-q", "../of-bare", "main"]);
    for root in ["proj", "linked", "of-bare"].map(|p| sb.join(p)) {
        let info = RepoInfo::load(&root).unwrap();
        assert_eq!(repo::shared_git_dir(&root), Some((info.common_dir, info.linked)), "{root:?}");
    }
    assert_eq!(repo::shared_git_dir(&r.join("a")), None, "not a worktree's top");
}

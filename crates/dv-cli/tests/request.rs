use dv_cli::OpenRequest;
use dv_cli::request::{self, Compare, Resolved};
use dv_core::DiffSpec;
use dv_core::compare::{Comparison, Preset, Revs, Subject};
use serde_json::json;

fn feat() -> Subject {
    Subject {
        branch: "feat".into(),
        detached: false,
        checked_out: true,
        base: "main".into(),
        remote: "origin".into(),
        upstream: Some("origin/feat".into()),
        revs: Revs::short("feat", "main", "origin"),
        available: Preset::ALL.to_vec(),
        has: Default::default(),
    }
}

fn preset(p: Preset, direct: bool, wip: bool, swapped: bool) -> Compare {
    Compare::Preset { preset: p, direct, wip, swapped }
}

fn resolved(c: Compare, s: &Subject) -> Resolved {
    c.resolve(s).unwrap_or_else(|e| panic!("{e}"))
}

fn error(c: Compare, s: &Subject) -> String {
    c.resolve(s).unwrap_err().0
}

#[test]
fn default_is_the_subjects_default_preset() {
    let r = resolved(Compare::Default, &feat());
    assert_eq!(r.comparison, Some(Comparison::new(Preset::RemoteBase)));
    assert_eq!(r.spec, DiffSpec::merge_base("origin/main", "feat"));
    assert_eq!(r.label, "origin/main...feat");
    let empty = Subject { available: vec![], ..feat() };
    assert!(error(Compare::Default, &empty).contains("nothing to compare"));
}

#[test]
fn presets_resolve_like_the_app() {
    let s = feat();
    let spec = |c| resolved(c, &s).spec;
    assert_eq!(spec(preset(Preset::Uncommitted, false, false, false)), DiffSpec::working_tree("HEAD", false));
    assert_eq!(spec(preset(Preset::LocalBase, false, false, false)), DiffSpec::merge_base("main", "feat"));
    assert_eq!(spec(preset(Preset::RemotePr, false, false, false)), DiffSpec::merge_base("origin/main", "origin/feat"));
    // Upstream is direct by itself; `direct: false` keeps the preset's mode.
    assert_eq!(spec(preset(Preset::Upstream, false, false, false)), DiffSpec::direct("origin/feat", "feat"));
    assert_eq!(spec(preset(Preset::RemoteBase, true, false, false)), DiffSpec::direct("origin/main", "feat"));
    assert_eq!(spec(preset(Preset::RemoteBase, false, true, false)), DiffSpec::working_tree("origin/main", true));
    assert_eq!(spec(preset(Preset::RemoteBase, true, true, false)), DiffSpec::working_tree("origin/main", false));
    let swapped = resolved(preset(Preset::RemotePr, false, false, true), &s);
    assert_eq!(swapped.spec, DiffSpec::merge_base("origin/feat", "origin/main"));
    assert_eq!(swapped.label, "origin/feat...origin/main");
    assert!(swapped.comparison.unwrap().swapped);
    // Uncommitted already targets the working tree and has no mode.
    assert_eq!(spec(preset(Preset::Uncommitted, true, true, false)), DiffSpec::working_tree("HEAD", false));
    assert_eq!(resolved(preset(Preset::Uncommitted, false, false, false), &s).label, "HEAD..working tree");
}

#[test]
fn presets_that_cannot_apply_are_errors() {
    let solo = Subject { available: vec![Preset::Uncommitted, Preset::LocalBase], ..feat() };
    let e = error(preset(Preset::RemotePr, false, false, false), &solo);
    assert!(e.contains("remote-pr") && e.contains("uncommitted, local-base"), "{e}");
    assert!(error(preset(Preset::Custom, false, false, false), &feat()).contains("custom"));
    assert!(error(preset(Preset::Uncommitted, false, false, true), &feat()).contains("swap"));
    let e = error(preset(Preset::RemotePr, false, true, false), &feat());
    assert!(e.contains("working tree"), "{e}");
    let elsewhere = Subject { checked_out: false, ..feat() };
    let e = error(preset(Preset::RemoteBase, false, true, false), &elsewhere);
    assert!(e.contains("not checked out"), "{e}");
    let detached = Subject { branch: "HEAD".into(), detached: true, ..feat() };
    assert!(error(preset(Preset::LocalBase, false, true, false), &detached).contains("working tree"));
    assert!(error(preset(Preset::LocalBase, false, true, true), &feat()).contains("swap"));
}

#[test]
fn ranges() {
    let s = feat();
    let r = resolved(Compare::Range { base: "v1".into(), target: Some("v2".into()), direct: false }, &s);
    assert_eq!((r.comparison, r.spec, r.label.as_str()), (None, DiffSpec::merge_base("v1", "v2"), "v1...v2"));
    let r = resolved(Compare::Range { base: "v1".into(), target: Some("v2".into()), direct: true }, &s);
    assert_eq!((r.spec, r.label.as_str()), (DiffSpec::direct("v1", "v2"), "v1..v2"));
    let r = resolved(Compare::Range { base: "v1".into(), target: None, direct: false }, &s);
    assert_eq!((r.spec, r.label.as_str()), (DiffSpec::working_tree("v1", true), "v1...working tree"));
    let elsewhere = Subject { checked_out: false, ..feat() };
    let e = error(Compare::Range { base: "v1".into(), target: None, direct: false }, &elsewhere);
    assert!(e.contains("not checked out"), "{e}");
}

#[test]
fn preset_names_match_serde() {
    for p in Preset::ALL {
        let name = request::preset_name(p);
        assert_eq!(serde_json::to_value(p).unwrap(), json!(name));
        assert_eq!(request::parse_preset(name), Some(p));
    }
    assert_eq!(request::parse_preset("custom"), None);
    assert_eq!(request::parse_preset("Upstream"), None);
}

#[test]
fn request_json_shape() {
    let req = OpenRequest {
        path: Some("/r/sub".into()),
        branch: Some("feat".into()),
        compare: preset(Preset::RemoteBase, false, true, false),
        file: Some("a.rs".into()),
        line: Some(3),
        new_tab: true,
    };
    assert_eq!(
        serde_json::to_value(&req).unwrap(),
        json!({
            "path": "/r/sub", "branch": "feat",
            "compare": {"kind": "preset", "preset": "remote-base", "direct": false, "wip": true, "swapped": false},
            "file": "a.rs", "line": 3, "new_tab": true
        })
    );
    assert_eq!(serde_json::to_value(Compare::Default).unwrap(), json!({"kind": "default"}));
    assert_eq!(
        serde_json::to_value(Compare::Range { base: "a".into(), target: None, direct: true }).unwrap(),
        json!({"kind": "range", "base": "a", "target": null, "direct": true})
    );
    // Missing fields default; unknown ones are ignored.
    let r: OpenRequest = serde_json::from_value(json!({"path": "/x", "later": 1})).unwrap();
    assert_eq!(r, OpenRequest { path: Some("/x".into()), ..Default::default() });
    let c: Compare = serde_json::from_value(json!({"kind": "preset", "preset": "upstream"})).unwrap();
    assert_eq!(c, preset(Preset::Upstream, false, false, false));
    for r in [req, OpenRequest::default()] {
        assert_eq!(serde_json::from_str::<OpenRequest>(&serde_json::to_string(&r).unwrap()).unwrap(), r);
    }
}

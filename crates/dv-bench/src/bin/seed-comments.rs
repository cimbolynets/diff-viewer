//! Comments on the bench fixture, for timing many of them: `DV_STATE_DIR=<dir> seed-comments N`
//! adds N to those the app keeps in `<dir>`, each on the first added line of a file of the
//! fixture's diff and answered by an agent. The fixture's target has to be a branch.

use dv_core::comments::{NewThread, Side, Store};
use dv_core::model::LineKind;
use dv_core::{DiffDocument, Target};

fn main() {
    let n: usize = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(100);
    let dir = std::env::var_os("DV_STATE_DIR").map(std::path::PathBuf::from).expect("DV_STATE_DIR");
    let (repo, spec) = dv_bench::fixture();
    let Target::Rev(branch) = &spec.target else { panic!("the target has to be a branch") };
    let commit = String::from_utf8(repo.run(&["rev-parse", "--verify", &format!("{branch}^{{commit}}")]).expect("the branch's commit")).unwrap();
    let commit = commit.trim();
    let (doc, _) = DiffDocument::load(&repo, &spec).expect("load fixture");
    let store = Store::open(&dir, &repo).expect("the comments");
    let mut added = 0;
    for f in &doc.diff.files {
        if added == n {
            break;
        }
        let Some(path) = f.new_path.as_deref() else { continue };
        let first = f.line_range().map(|i| &doc.diff.lines[i as usize]).find(|l| l.kind == LineKind::Added);
        let Some(line) = first.map(|l| l.new_no) else { continue };
        let Ok(Some(content)) = repo.read_file(Some(commit), path) else { continue };
        let new = NewThread { branch, commit, uncommitted: false, path, side: Side::New, start: line, end: line, text: "Why is this needed here?", content: &content };
        let t = store.add(&new).expect("add a comment");
        store.reply(t.id, Some("Claude"), "It keeps the old behaviour for callers that pass nothing.").expect("answer it");
        added += 1;
    }
    println!("{added} comments on {} {}", repo.path().display(), spec.range());
}

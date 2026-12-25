//! Loads the benchmark fixture through dv-core and prints its size and core timings.

use dv_core::highlight;
use dv_core::model::FileStatus;
use dv_core::search::{SearchOptions, search};
use dv_core::tree::FileTree;
use dv_core::snapshot::Texts;
use dv_core::{DiffDocument, DiffSpec, Layout, Repo, RepoInfo, RowKind, Target, commits};
use std::collections::HashSet;
use std::time::Instant;

fn main() {
    let (repo, spec) = dv_bench::fixture();
    let t = Instant::now();
    let (mut doc, timings) = DiffDocument::load(&repo, &spec).expect("load fixture");
    let total = t.elapsed();
    let t = Instant::now();
    doc.highlight_all();
    let highlight = t.elapsed();
    let lines = doc.rows.iter().filter(|r| r.kind == RowKind::Line).count();
    let cards = doc.cards.iter().filter(|c| c.is_some()).count();
    println!("{} {}", repo.path().display(), spec.range());
    println!(
        "files {}  +{} −{}  rows {}  line rows {}  cards {}  text {:.1} MB  spans {}",
        doc.diff.files.len(),
        doc.diff.additions(),
        doc.diff.deletions(),
        doc.rows.len(),
        lines,
        cards,
        doc.diff.text.len() as f64 / 1e6,
        doc.highlights.span_count()
    );
    println!(
        "git {:.0} ms  parse {:.0} ms  prepare {:.0} ms  total {:.0} ms  highlight (background in the app) {:.0} ms",
        timings.git.as_secs_f64() * 1e3,
        timings.parse.as_secs_f64() * 1e3,
        timings.prepare.as_secs_f64() * 1e3,
        total.as_secs_f64() * 1e3,
        highlight.as_secs_f64() * 1e3
    );
    highlight_timings(&repo, &spec);
    let t = Instant::now();
    let r = search(&doc, dv_bench::SEARCH_QUERY, SearchOptions::default()).unwrap();
    println!("search {:?}: {} matches in {} files, {:.1} ms", dv_bench::SEARCH_QUERY, r.matches.len(), r.files.len(), t.elapsed().as_secs_f64() * 1e3);
    let t = Instant::now();
    let tree = FileTree::build(&doc.diff);
    let rows = tree.rows(&doc.diff, &HashSet::new());
    println!("tree: {} rows in {:.1} ms", rows.len(), t.elapsed().as_secs_f64() * 1e3);
    for run in ["cold", "warm"] {
        let t = Instant::now();
        let info = RepoInfo::load(repo.path()).expect("repo info");
        println!(
            "repo info ({run}): {} branches, {} worktrees, base {:?}, {:.1} ms",
            info.branches.len(),
            info.worktrees.len(),
            info.base_ref(),
            t.elapsed().as_secs_f64() * 1e3
        );
    }
    let wt = DiffSpec::working_tree("HEAD", true);
    let t = Instant::now();
    let raw = repo.diff(&wt).expect("working tree diff");
    println!("{}: {} bytes in {:.1} ms", wt.range(), raw.len(), t.elapsed().as_secs_f64() * 1e3);
    for c in doc.cards.iter().enumerate().filter_map(|(i, c)| c.map(|_| i)) {
        println!("  card: {} — {}", doc.diff.files[c].path(), doc.card_label(c));
    }
    if let Target::Rev(target) = &spec.target {
        commit_timings(&repo, &spec.base, target);
        layout_and_reveal_timings(&repo, &mut doc, target);
    }
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1e3
}

/// Highlighting from each file's start, its new side read as the app reads it (batch by batch),
/// against each hunk on its own; the first screen both ways, read with it; the files that cost
/// the most.
/// The files that take longest to highlight from their starts, one at a time.
fn slowest(repo: &Repo, spec: &DiffSpec, rev: Option<&str>) {
    let (mut doc, _) = DiffDocument::load(repo, spec).expect("load fixture");
    let mut texts = Texts::open(repo, rev).expect("texts");
    let mut took: Vec<(f64, String, u32)> = Vec::new();
    while doc.highlight_pending() {
        let batch = doc.highlight_batch(0, 8_000);
        let got = texts.read(&highlight::texts_wanted(&doc.diff, &batch));
        let mut spans = Vec::new();
        for w in &batch {
            let t = Instant::now();
            spans.extend(highlight::highlight_work_in(&doc.diff, std::slice::from_ref(w), &|p| got.get(p).map(String::as_str)));
            let f = &doc.diff.files[w.file()];
            took.push((ms(t), f.path().to_owned(), w.len(&doc.diff)));
        }
        doc.apply_highlights(&batch, spans);
    }
    let total: f64 = took.iter().map(|t| t.0).sum();
    took.sort_by(|a, b| b.0.total_cmp(&a.0));
    println!("highlight one at a time {total:.0} ms; the slowest:");
    for (ms, path, lines) in took.iter().take(12) {
        println!("  {ms:>9.0} ms  {lines:>6} lines  {path}");
    }
}

fn highlight_timings(repo: &Repo, spec: &DiffSpec) {
    let rev = match &spec.target {
        Target::Rev(t) => Some(t.as_str()),
        Target::WorkingTree => None,
    };
    let (mut doc, _) = DiffDocument::load(repo, spec).expect("load fixture");
    let t = Instant::now();
    while doc.highlight_pending() {
        let batch = doc.highlight_batch(0, 8_000);
        let spans = highlight::highlight_work(&doc.diff, &batch);
        doc.apply_highlights(&batch, spans);
    }
    println!("highlight in the app's batches, hunks alone {:.0} ms", ms(t));
    let (mut doc, _) = DiffDocument::load(repo, spec).expect("load fixture");
    let mut texts = Texts::open(repo, rev).expect("texts");
    let (t, mut reading, mut read) = (Instant::now(), 0., 0usize);
    while doc.highlight_pending() {
        let batch = doc.highlight_batch(0, 8_000);
        let r = Instant::now();
        let got = texts.read(&highlight::texts_wanted(&doc.diff, &batch));
        reading += ms(r);
        read += got.values().map(String::len).sum::<usize>();
        let spans = highlight::highlight_work_in(&doc.diff, &batch, &|p| got.get(p).map(String::as_str));
        doc.apply_highlights(&batch, spans);
    }
    println!("highlight in the app's batches, from files' starts {:.0} ms, of it reading {:.0} ms ({:.1} MB)", ms(t), reading, read as f64 / 1e6);
    slowest(repo, spec, rev);
    for with in [false, true, false, true] {
        let t = Instant::now();
        let d = if with {
            std::thread::scope(|s| {
                let texts = s.spawn(|| Texts::open(repo, rev).ok());
                let (mut d, _) = DiffDocument::load(repo, spec).expect("load fixture");
                let mut texts = texts.join().unwrap();
                d.highlight_head_in(150, |p| texts.as_mut().map(|t| t.read(p)).unwrap_or_default());
                d
            })
        } else {
            let (mut d, _) = DiffDocument::load(repo, spec).expect("load fixture");
            d.highlight_head(150);
            d
        };
        let files = d.diff.files.len();
        println!("load and first screen (150 lines) {}: {:.1} ms ({files} files)", if with { "from files' starts" } else { "hunks alone" }, ms(t));
    }
    let all: Vec<highlight::Work> = (0..doc.diff.files.len() as u32).map(highlight::Work::File).collect();
    let got = texts.read(&highlight::texts_wanted(&doc.diff, &all));
    let mut costs: Vec<(f64, f64, usize)> = (0..doc.diff.files.len())
        .filter_map(|f| {
            let text = got.get(doc.diff.files[f].new_path.as_ref()?)?;
            let t = Instant::now();
            highlight::highlight_file_head_in(&doc.diff, f, u32::MAX, None);
            let alone = ms(t);
            let t = Instant::now();
            highlight::highlight_file_head_in(&doc.diff, f, u32::MAX, Some(text));
            Some((ms(t), alone, f))
        })
        .collect();
    costs.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (with, alone, f) in costs.iter().take(3) {
        let path = doc.diff.files[*f].path();
        println!("  costliest from its start: {path} ({} KB): {with:.1} ms, hunks alone {alone:.1} ms", got[path].len() / 1024);
    }
}

fn commit_timings(repo: &Repo, base: &str, target: &str) {
    let t = Instant::now();
    let list = commits::list(repo, base, target).expect("commits");
    let files: usize = list.iter().map(|c| c.files.len()).sum();
    println!("commits::list {base}..{target}: {} commits, {files} file changes, {:.0} ms", list.len(), ms(t));
    let t = Instant::now();
    let patches = commits::patches(repo, base, target, 3).expect("patches");
    let lines: usize = patches.iter().map(|(_, d)| d.lines.len()).sum();
    let text: usize = patches.iter().map(|(_, d)| d.text.len()).sum();
    println!("commits::patches: {} diffs, {lines} lines, {:.1} MB text, {:.0} ms", patches.len(), text as f64 / 1e6, ms(t));
    // The newest commits and the biggest one.
    let mut picks: Vec<usize> = (0..list.len().min(3)).collect();
    if let Some(big) = (0..patches.len()).max_by_key(|&i| patches[i].1.lines.len()) {
        picks.push(big);
    }
    for i in picks {
        let t = Instant::now();
        let (d, tm) = DiffDocument::load_commit(repo, &list[i].sha, 3).expect("load commit");
        println!(
            "load_commit {} ({} files, {} lines): git {:.1} ms, parse {:.1} ms, prepare {:.1} ms, total {:.1} ms",
            &list[i].sha[..10],
            d.diff.files.len(),
            d.diff.lines.len(),
            tm.git.as_secs_f64() * 1e3,
            tm.parse.as_secs_f64() * 1e3,
            tm.prepare.as_secs_f64() * 1e3,
            ms(t)
        );
    }
}

fn layout_and_reveal_timings(repo: &Repo, doc: &mut DiffDocument, target: &str) {
    for layout in [Layout::Split, Layout::Unified, Layout::Split] {
        let t = Instant::now();
        doc.set_layout(layout);
        println!("set_layout({layout:?}): {} rows, {:.1} ms", doc.rows.len(), ms(t));
    }
    // The modified file with the most lines hidden above its last hunk, revealed completely.
    let file = (0..doc.diff.files.len())
        .filter(|&i| {
            let f = &doc.diff.files[i];
            !f.binary && f.status == FileStatus::Modified && !f.hunks.is_empty()
        })
        .max_by_key(|&i| {
            let f = &doc.diff.files[i];
            let end = f.hunks.last().map_or(0, |h| h.new_start + h.new_count);
            end.saturating_sub(f.hunks.iter().map(|h| h.new_count).sum())
        })
        .expect("a modified file");
    let path = doc.diff.files[file].path().to_owned();
    let t = Instant::now();
    let bytes = repo.read_file(Some(target), &path).expect("read_file").expect("file exists");
    let text = String::from_utf8_lossy(&bytes).into_owned();
    println!("read_file {path}: {} bytes, {} lines, {:.1} ms", bytes.len(), text.lines().count(), ms(t));
    let gaps = doc.diff.files[file].hunks.len() + 1;
    let (t, mut revealed, mut slowest) = (Instant::now(), 0, 0.0f64);
    for gap in 0..gaps {
        let g = Instant::now();
        revealed += doc.reveal_context(file, gap, &text, None);
        slowest = slowest.max(ms(g));
    }
    println!(
        "reveal_context(.., None) on {gaps} gaps: {revealed} lines, {:.1} ms total, slowest gap {slowest:.1} ms (split, {} rows)",
        ms(t),
        doc.rows.len()
    );
}

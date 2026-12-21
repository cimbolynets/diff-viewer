//! Runs builds of the app (`--features bench`) through the benchmark scenario, normal and
//! CPU-throttled, and compares them.
//!
//! bench-run --out DIR [--runs N] [--tiers normal,throttled] NAME=BINARY [NAME=BINARY ...]
//!
//! "throttled" runs the binary under `taskpolicy -b` (background QoS: efficiency
//! cores only, roughly 3.6× slower single-thread on an M5 Pro).

use dv_bench::{Report, median};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

fn main() {
    let mut out = PathBuf::from("bench/results/latest");
    let mut runs = 3usize;
    let mut tiers = vec!["normal".to_owned(), "throttled".to_owned()];
    let mut builds: Vec<(String, PathBuf)> = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--out" => out = args.next().expect("--out DIR").into(),
            "--runs" => runs = args.next().expect("--runs N").parse().expect("number"),
            "--tiers" => tiers = args.next().expect("--tiers LIST").split(',').map(str::to_owned).collect(),
            s => {
                let (n, p) = s.split_once('=').expect("NAME=BINARY");
                // Their reports would be told apart only by it.
                assert!(builds.iter().all(|(b, _)| b != n), "two builds named {n}");
                builds.push((n.to_owned(), PathBuf::from(p)));
            }
        }
    }
    assert!(!builds.is_empty(), "no binaries given");
    let raw = out.join("raw");
    std::fs::create_dir_all(&raw).expect("create output dir");

    let mut reports: BTreeMap<(String, String), Vec<Report>> = BTreeMap::new();
    // Each with the build, tier and run it is of.
    let mut records: Vec<serde_json::Value> = Vec::new();
    let mut failed = 0;
    for run in 0..runs {
        for tier in &tiers {
            for (name, bin) in &builds {
                let path = raw.join(format!("{name}-{tier}-{run}.json"));
                let _ = std::fs::remove_file(&path);
                let mut cmd = if tier == "throttled" {
                    let mut c = Command::new("taskpolicy");
                    c.arg("-b").arg(bin);
                    c
                } else {
                    Command::new(bin)
                };
                let t0 = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
                // Its diagnostics go to a file (a pipe read only at the end could fill up
                // and stall it), its state to a directory of its own.
                let log_path = raw.join(format!("{name}-{tier}-{run}.log"));
                let log = std::fs::File::create(&log_path).expect("create log");
                cmd.env("DV_BENCH_OUT", &path)
                    .env("DV_BENCH_T0", t0.to_string())
                    .env("DV_BENCH_LABEL", tier)
                    .env("DV_STATE_DIR", out.join("state"))
                    .stdout(Stdio::null())
                    .stderr(log);
                eprint!("run {run} {tier:>9} {name:<10} … ");
                let start = Instant::now();
                let mut child = cmd.spawn().expect("spawn binary");
                let status = loop {
                    if let Some(s) = child.try_wait().expect("wait") {
                        break Some(s);
                    }
                    if start.elapsed() > Duration::from_secs(120) {
                        let _ = child.kill();
                        let _ = child.wait();
                        break None;
                    }
                    std::thread::sleep(Duration::from_millis(50));
                };
                let report = std::fs::read_to_string(&path).ok().and_then(|s| serde_json::from_str::<Report>(&s).ok());
                // One that crashed or hung after writing its report didn't finish either.
                match report.filter(|_| status.is_some_and(|s| s.success())) {
                    Some(r) => {
                        eprintln!("ok ({:.1}s)", start.elapsed().as_secs_f64());
                        records.push(serde_json::json!({ "build": name, "tier": tier, "run": run, "report": &r }));
                        reports.entry((tier.clone(), name.clone())).or_default().push(r);
                    }
                    None => {
                        failed += 1;
                        let err = std::fs::read_to_string(&log_path).unwrap_or_default();
                        let how = status.map_or("stopped after 2 minutes".to_owned(), |s| s.to_string());
                        eprintln!("FAILED ({how})\n{}", err.lines().rev().take(15).collect::<Vec<_>>().join("\n"));
                    }
                }
                std::thread::sleep(Duration::from_secs(2));
            }
        }
    }

    std::fs::write(out.join("reports.json"), serde_json::to_string_pretty(&records).unwrap()).unwrap();
    let md = summary(&reports, &tiers);
    std::fs::write(out.join("summary.md"), &md).unwrap();
    println!("{md}");
    if failed > 0 {
        eprintln!("{failed} runs failed: they are not in the summary");
        std::process::exit(1);
    }
}

fn summary(reports: &BTreeMap<(String, String), Vec<Report>>, tiers: &[String]) -> String {
    let mut md = String::new();
    md.push_str("Medians across runs. Frame interval p95 in ms; jank = share of frames over 1.5× vsync.\n\n");
    for tier in tiers {
        md.push_str(&format!("### {tier}\n\n"));
        md.push_str("| build | runs | first frame ms | RSS MB | CPU s | scroll fps / p95 / jank | fling fps / p95 / jank | jumps fps / p95 / jank | search fps / p95 / jank |\n");
        md.push_str("|---|---|---|---|---|---|---|---|---|\n");
        for ((t, name), rs) in reports {
            if t != tier {
                continue;
            }
            let m = |f: &dyn Fn(&Report) -> f64| median(&rs.iter().map(f).collect::<Vec<_>>()).unwrap_or(0.0);
            let phase = |p: &str| {
                let g = |f: &dyn Fn(&dv_bench::PhaseStats) -> f64| {
                    median(&rs.iter().filter_map(|r| r.phases.iter().find(|x| x.phase == p)).map(f).collect::<Vec<_>>()).unwrap_or(0.0)
                };
                format!("{:.0} / {:.1} / {:.0}%", g(&|x| x.fps), g(&|x| x.p95_ms), g(&|x| x.janky_pct))
            };
            md.push_str(&format!(
                "| {name} | {} | {:.0} | {:.0} | {:.2} | {} | {} | {} | {} |\n",
                rs.len(),
                m(&|r| r.ttff_ms.unwrap_or(0.0)),
                m(&|r| r.rss_peak_mb),
                m(&|r| r.cpu_user_s + r.cpu_sys_s),
                phase("scroll"),
                phase("fling"),
                phase("jumps"),
                phase("search"),
            ));
        }
        md.push('\n');
    }
    md
}

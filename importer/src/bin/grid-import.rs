//! `grid-import`: imports Excel workbooks and prints the scoreboard.
//!
//! ```sh
//! cargo run --release --manifest-path importer/Cargo.toml -- \
//!     <file or folder>... [--out <folder>] [--summary <file.jsonl>] [--jobs <n>] [--limit <n>]
//! ```
//!
//! With `--out`, each workbook's `.grid` file and its report
//! (`<name>.report.txt`) are written there. `--summary` writes one JSON line
//! per workbook. The scoreboard goes to stdout at the end.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use grid_importer::report::{Report, Tally, json};

/// The time now, in milliseconds since 1970 UTC.
fn now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_millis() as f64)
}

fn clock() -> f64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64() * 1000.0
}

struct Args {
    inputs: Vec<PathBuf>,
    out: Option<PathBuf>,
    summary: Option<PathBuf>,
    jobs: usize,
    limit: Option<usize>,
}

fn args() -> Args {
    let mut parsed = Args {
        inputs: Vec::new(),
        out: None,
        summary: None,
        jobs: std::thread::available_parallelism().map_or(1, |n| n.get()),
        limit: None,
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--out" => parsed.out = args.next().map(PathBuf::from),
            "--summary" => parsed.summary = args.next().map(PathBuf::from),
            "--jobs" => parsed.jobs = args.next().and_then(|n| n.parse().ok()).unwrap_or(1),
            "--limit" => parsed.limit = args.next().and_then(|n| n.parse().ok()),
            _ => parsed.inputs.push(PathBuf::from(arg)),
        }
    }
    if parsed.inputs.is_empty() {
        eprintln!(
            "usage: grid-import <file or folder>... [--out <folder>] [--summary <file.jsonl>] [--jobs <n>] [--limit <n>]"
        );
        std::process::exit(2);
    }
    parsed
}

fn workbooks(inputs: &[PathBuf]) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for input in inputs {
        if input.is_dir() {
            let mut found: Vec<PathBuf> = std::fs::read_dir(input)
                .expect("folder")
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| {
                    p.extension().is_some_and(|e| {
                        ["xlsx", "xlsm", "xlsb", "xls"]
                            .iter()
                            .any(|x| e.eq_ignore_ascii_case(x))
                    })
                })
                .collect();
            found.sort();
            files.extend(found);
        } else {
            files.push(input.clone());
        }
    }
    files
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

enum Outcome {
    Done(Box<Report>),
    Failed(String, String),
}

fn one(path: &Path, out: Option<&Path>) -> Outcome {
    let name = file_name(path);
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) => return Outcome::Failed(name, e.to_string()),
    };
    let result =
        std::panic::catch_unwind(|| grid_importer::import(&bytes, &name, clock, Some(now())));
    match result {
        Ok(Ok(imported)) => {
            if let Some(out) = out {
                let stem = path
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let _ = std::fs::write(out.join(format!("{stem}.grid")), &imported.grid);
                let _ = std::fs::write(
                    out.join(format!("{stem}.report.txt")),
                    imported.report.text(),
                );
            }
            Outcome::Done(Box::new(imported.report))
        }
        Ok(Err(e)) => Outcome::Failed(name, e),
        Err(panic) => {
            let message = panic
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| panic.downcast_ref::<&str>().map(|s| s.to_string()))
                .unwrap_or_default();
            Outcome::Failed(name, format!("panic: {message}"))
        }
    }
}

fn share(part: usize, whole: usize) -> String {
    if whole == 0 {
        "-".into()
    } else {
        format!("{:.1}%", 100.0 * part as f64 / whole as f64)
    }
}

fn merge(into: &mut Tally, from: &Tally) {
    for (reason, (n, examples)) in &from.reasons {
        let entry = into.reasons.entry(reason.clone()).or_default();
        entry.0 += n;
        if entry.1.is_empty()
            && let Some(first) = examples.first()
        {
            entry.1.push(first.clone());
        }
    }
}

fn print_tally(title: &str, tally: &Tally, whole: usize) {
    println!(
        "  {title}: {} ({})",
        tally.total(),
        share(tally.total(), whole)
    );
    let mut rows: Vec<(&String, &(usize, Vec<String>))> = tally.reasons.iter().collect();
    rows.sort_by_key(|row| std::cmp::Reverse(row.1.0));
    for (reason, (n, examples)) in rows.into_iter().take(12) {
        println!("    {n:>10}  {:<44} {}", reason, share(*n, whole));
        if let Some(e) = examples.first() {
            let e: String = e.chars().take(110).collect();
            println!("                e.g. {e}");
        }
    }
}

fn scoreboard(reports: &[Report], failed: &[(String, String)]) {
    let formulas: usize = reports.iter().map(|r| r.formulas).sum();
    let converted: usize = reports.iter().map(|r| r.converted).sum();
    let compared: usize = reports.iter().map(|r| r.compared).sum();
    let same: usize = reports.iter().map(|r| r.same).sum();
    let mut left_out = Tally::default();
    let mut refused = Tally::default();
    let mut differs = Tally::default();
    let mut not_imported = Tally::default();
    for r in reports {
        merge(&mut left_out, &r.left_out);
        merge(&mut refused, &r.refused);
        merge(&mut differs, &r.differs);
        merge(&mut not_imported, &r.not_imported);
    }
    println!(
        "\nScoreboard: {} workbooks imported, {} not read",
        reports.len(),
        failed.len()
    );
    let mut why: BTreeMap<String, usize> = BTreeMap::new();
    for (_, e) in failed {
        let short: String = e.chars().take(60).collect();
        *why.entry(short).or_default() += 1;
    }
    for (e, n) in why.iter().take(8) {
        println!("    {n:>10}  not read: {e}");
    }
    println!(
        "\nConverted: {converted} of {formulas} formulas ({})",
        share(converted, formulas)
    );
    print_tally("left out by the importer", &left_out, formulas);
    print_tally("refused by the engine", &refused, formulas);
    println!(
        "\nSame answers: {same} of {compared} compared ({})",
        share(same, compared)
    );
    print_tally("different", &differs, compared);
    if let Some(big) = reports.iter().max_by_key(|r| r.formulas) {
        let t = &big.times;
        println!(
            "\nSpeed: largest workbook {} ({} formulas, {} cells): {:.2} s\n  read {:.0} ms, cut {:.0} ms, values {:.0} ms, formulas {:.0} ms, compare {:.0} ms, save {:.0} ms; .grid {} KB",
            big.file,
            big.formulas,
            big.cells,
            t.total / 1000.0,
            t.read,
            t.cut,
            t.values,
            t.formulas,
            t.compare,
            t.save,
            big.grid_bytes / 1024
        );
    }
    let total: f64 = reports.iter().map(|r| r.times.total).sum();
    println!("  all workbooks: {:.1} s of import time", total / 1000.0);
    let mut per_sheet: Vec<usize> = reports
        .iter()
        .flat_map(|r| r.blocks_per_sheet.iter().copied())
        .collect();
    per_sheet.sort_unstable();
    if !per_sheet.is_empty() {
        let at = |q: f64| per_sheet[((per_sheet.len() - 1) as f64 * q) as usize];
        let sum: usize = per_sheet.iter().sum();
        let one = per_sheet.iter().filter(|&&n| n == 1).count();
        let over_100 = per_sheet.iter().filter(|&&n| n > 100).count();
        println!(
            "\nBlocks: {sum} on {} sheets. Per sheet: mean {:.1}, median {}, 90th {}, 99th {}, most {}. One block: {} of sheets; over 100: {} sheets.",
            per_sheet.len(),
            sum as f64 / per_sheet.len() as f64,
            at(0.5),
            at(0.9),
            at(0.99),
            per_sheet[per_sheet.len() - 1],
            share(one, per_sheet.len()),
            over_100
        );
    }
    print_tally(
        "not brought across yet (counts)",
        &not_imported,
        not_imported.total(),
    );
    let sum = |f: fn(&Report) -> usize| -> usize { reports.iter().map(f).sum() };
    let styled = sum(|r| r.looks.styled);
    let exact = sum(|r| r.looks.exact);
    let across = sum(|r| r.looks.across());
    println!(
        "\nLooks: {across} of {styled} styled cells came across ({}); every part exact: {exact} ({}). Styled empty cells outside every block: {}.",
        share(across, styled),
        share(exact, styled),
        sum(|r| r.looks.outside)
    );
    println!(
        "  sizes: {} columns, {} rows; validation: {} of {} cells; comments: {} of {}",
        sum(|r| r.looks.sized.0),
        sum(|r| r.looks.sized.1),
        sum(|r| r.looks.validated.1),
        sum(|r| r.looks.validated.0),
        sum(|r| r.looks.comments.1),
        sum(|r| r.looks.comments.0)
    );
    let mut near = Tally::default();
    let mut left = Tally::default();
    for r in reports {
        merge(&mut near, &r.looks.near);
        merge(&mut left, &r.looks.left);
    }
    print_tally("came close (styled cells)", &near, styled);
    print_tally("left out (cells, lines or comments)", &left, left.total());
}

fn main() {
    let args = args();
    let mut files = workbooks(&args.inputs);
    if let Some(limit) = args.limit {
        files.truncate(limit);
    }
    if let Some(out) = &args.out {
        std::fs::create_dir_all(out).expect("output folder");
    }
    let next = AtomicUsize::new(0);
    let reports = Mutex::new(Vec::new());
    let failed = Mutex::new(Vec::new());
    let lines = Mutex::new(String::new());
    let done = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..args.jobs.max(1) {
            scope.spawn(|| {
                loop {
                    let at = next.fetch_add(1, Ordering::Relaxed);
                    let Some(path) = files.get(at) else { break };
                    let line = match one(path, args.out.as_deref()) {
                        Outcome::Done(report) => {
                            let line = report.json();
                            reports.lock().unwrap().push(*report);
                            line
                        }
                        Outcome::Failed(name, e) => {
                            let line =
                                format!("{{\"file\":{},\"error\":{}}}", json(&name), json(&e));
                            failed.lock().unwrap().push((name, e));
                            line
                        }
                    };
                    let mut all = lines.lock().unwrap();
                    all.push_str(&line);
                    all.push('\n');
                    let n = done.fetch_add(1, Ordering::Relaxed) + 1;
                    if files.len() > 20 && n.is_multiple_of(500) {
                        eprintln!("{n} of {} workbooks", files.len());
                    }
                }
            });
        }
    });
    if let Some(summary) = &args.summary {
        std::fs::write(summary, lines.into_inner().unwrap()).expect("summary");
    }
    let mut reports = reports.into_inner().unwrap();
    reports.sort_by(|a, b| a.file.cmp(&b.file));
    if reports.len() == 1 && failed.lock().unwrap().is_empty() {
        print!("{}", reports[0].text());
    }
    scoreboard(&reports, &failed.into_inner().unwrap());
}

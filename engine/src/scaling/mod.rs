//! The scaling runner (`bench` feature only): every action on every source
//! at 100, 1,000 and 10,000 formulas, to read the direction of growth rather
//! than one size's time. Manual and local only:
//! `cargo bench --features bench --bench scaling` (or `cargo bench --features bench --bench
//! scaling -- [options]` in `engine/`).
//!
//! Sources are the seven synthetic sheets of the graph harness, the small
//! converted Excel fixtures in `benches/fixtures/`, and a larger converted
//! corpus in the folder `SCALING_CORPUS` names, when it is set; skipped with
//! a message when that folder isn't there.
//!
//! Each source and size runs in a child process. The parent watches its
//! output: a single run (one sample of one action) that takes more than 10 s
//! is stopped and counts as a fail, and that action is skipped at the larger
//! sizes. The report gives, per action, the time at each size, the ratio for
//! each 10x step and the growth exponent (the slope on a log-log plot).
//!
//! Options: `--sizes 100,1000,10000`, `--only <source>,...`, `--actions
//! <action>,...`, `--out <file.jsonl>`, `--wasm <file.wasm>` (children run
//! the wasm build under Node's WASI, `benches/wasi-run.mjs`), `--cap <s>`.

mod actions;
pub(crate) mod book;
mod edits;
pub(crate) mod load;
mod report;
mod sheets;

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use actions::ACTIONS;
use book::Book;

/// Where a book comes from: a synthetic sheet's name, or a `.blocks` file.
fn source_book(source: &str, n: usize) -> Option<Book> {
    if let Some(book) = sheets::make(source, n as u32) {
        return Some(book);
    }
    let text = std::fs::read_to_string(source).ok()?;
    Book::parse(&text).ok()
}

pub(crate) fn fixture_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("benches")
            .join("fixtures"),
    ];
    if let Ok(corpus) = std::env::var("SCALING_CORPUS") {
        dirs.push(PathBuf::from(corpus));
    }
    dirs
}

pub(crate) fn blocks_in(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        eprintln!("scaling: {} isn't there, skipped", dir.display());
        return Vec::new();
    };
    let mut found: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "blocks"))
        .collect();
    found.sort();
    found
}

/// The entry point of `benches/scaling.rs`.
pub fn main() {
    let args: Vec<String> = std::env::args().skip(1).filter(|a| a != "--bench").collect();
    if args.first().map(String::as_str) == Some("one") {
        // A child: `one <source> <n> <actions>`.
        let (Some(source), Some(n), Some(list)) = (args.get(1), args.get(2), args.get(3)) else {
            eprintln!("usage: one <source> <n> <actions>");
            return;
        };
        let n: usize = n.parse().unwrap_or(100);
        let actions: Vec<&str> = list.split(',').collect();
        let Some(book) = source_book(source, n) else {
            println!("{{\"source\":\"{source}\",\"n\":{n},\"action\":\"load\",\"failed\":\"no such source\"}}");
            return;
        };
        let name = Path::new(source)
            .file_stem()
            .map_or(source.clone(), |s| s.to_string_lossy().into_owned());
        actions::run(&name, &book, n, &actions, &load::functions());
        return;
    }
    let option = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let sizes: Vec<usize> = option("--sizes")
        .unwrap_or_else(|| "100,1000,10000".into())
        .split(',')
        .filter_map(|s| s.parse().ok())
        .collect();
    let cap = Duration::from_secs_f64(option("--cap").and_then(|s| s.parse().ok()).unwrap_or(10.0));
    let wanted: Option<Vec<String>> = option("--only").map(|s| s.split(',').map(String::from).collect());
    let action_list: Vec<String> = option("--actions")
        .map(|s| s.split(',').map(String::from).collect())
        .unwrap_or_else(|| ACTIONS.iter().map(|a| a.to_string()).collect());
    let mut sources: Vec<String> = sheets::NAMES.iter().map(|s| s.to_string()).collect();
    for dir in fixture_dirs() {
        sources.extend(blocks_in(&dir).into_iter().map(|p| p.to_string_lossy().into_owned()));
    }
    let stem = |s: &str| {
        Path::new(s)
            .file_stem()
            .map_or(s.to_string(), |x| x.to_string_lossy().into_owned())
    };
    if let Some(wanted) = &wanted {
        sources.retain(|s| wanted.iter().any(|w| *w == stem(s)));
    }
    let wasm = option("--wasm");
    let mut lines = Vec::new();
    for source in &sources {
        let mut failed: Vec<String> = Vec::new();
        for &n in &sizes {
            let left: Vec<String> = action_list.iter().filter(|a| !failed.contains(a)).cloned().collect();
            if left.is_empty() || failed.iter().any(|f| f == "load") {
                break;
            }
            eprintln!("scaling: {} at {n}", stem(source));
            let (got, over) = child(source, n, &left, cap, wasm.as_deref());
            for line in &got {
                eprintln!("  {line}");
            }
            lines.extend(got);
            for action in over {
                lines.push(format!(
                    "{{\"source\":\"{}\",\"n\":{n},\"action\":\"{action}\",\"failed\":\"over {} s\"}}",
                    stem(source),
                    cap.as_secs_f64()
                ));
                failed.push(action);
            }
        }
    }
    let out = option("--out").unwrap_or_else(|| "target/scaling.jsonl".into());
    if let Err(error) = std::fs::write(&out, lines.join("\n") + "\n") {
        eprintln!("scaling: can't write {out}: {error}");
    }
    println!("{}", report::table(&lines, &sizes));
}

/// Runs one source at one size in a child process, again for the actions
/// left when one goes over the cap. Answers the JSON lines and the actions
/// that went over.
fn child(source: &str, n: usize, actions: &[String], cap: Duration, wasm: Option<&str>) -> (Vec<String>, Vec<String>) {
    let mut lines = Vec::new();
    let mut over = Vec::new();
    let mut left: Vec<String> = actions.to_vec();
    while !left.is_empty() {
        let me = std::env::current_exe().expect("the runner's own path");
        let mut command = match wasm {
            Some(file) => {
                let mut c = Command::new("node");
                let runner = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("benches")
                    .join("wasi-run.mjs");
                c.arg("--no-warnings").arg(runner).arg(file);
                c
            }
            None => Command::new(me),
        };
        command
            .arg("one")
            .arg(source)
            .arg(n.to_string())
            .arg(left.join(","))
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        let Ok(mut process) = command.spawn() else {
            eprintln!("scaling: can't start a child");
            return (lines, over);
        };
        let stdout = process.stdout.take().expect("piped");
        let (send, receive) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if send.send(line).is_err() {
                    break;
                }
            }
        });
        let mut current = String::from("load");
        let mut finished = Vec::new();
        let mut timed_out = false;
        loop {
            match receive.recv_timeout(cap) {
                Ok(line) => {
                    if let Some(action) = line.strip_prefix("start ") {
                        current = action.to_string();
                    } else if line.starts_with('{') {
                        if let Some(action) = report::field(&line, "action") {
                            finished.push(action);
                        }
                        lines.push(line);
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    let _ = process.kill();
                    timed_out = true;
                    break;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        let _ = process.wait();
        if !timed_out {
            if !finished.contains(&current) && left.contains(&current) {
                lines.push(format!(
                    "{{\"source\":\"{source}\",\"n\":{n},\"action\":\"{current}\",\"failed\":\"crashed\"}}"
                ));
            }
            break;
        }
        // The action that went over, and those measured with it.
        let with: Vec<&str> = match current.as_str() {
            "load" => ACTIONS.to_vec(),
            "cell" => vec!["cell", "chain"],
            "fill" => vec!["fill", "undo_fill"],
            "rows_ins" => vec!["rows_ins", "rows_del"],
            "cols_ins" => vec!["cols_ins", "cols_del"],
            other => vec![other],
        };
        for action in with {
            if left.iter().any(|a| a == action) && !finished.iter().any(|f| f == action) {
                over.push(action.to_string());
            }
        }
        left.retain(|a| !finished.contains(a) && !over.contains(a));
    }
    (lines, over)
}

//! R192–R199: how big the file is and how long save and open take, on the
//! benchmark fixtures and the Excel corpus. Manual and local only
//! (`cargo bench --features bench --bench file`, `-- --wasm` for the browser's engine).
//! Prints one JSON line per workbook.

use std::time::Instant;

use crate::file::{KeptFile, open, save};
use crate::scaling::book::Book;
use crate::scaling::load;

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

fn timed<T>(runs: usize, mut f: impl FnMut() -> T) -> (f64, T) {
    let mut times = Vec::with_capacity(runs);
    let mut last = None;
    for _ in 0..runs {
        let start = Instant::now();
        last = Some(f());
        times.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    (median(times), last.unwrap())
}

/// Runs the file benchmark with the command line's arguments.
pub fn main() {
    let args: Vec<String> = std::env::args().skip(1).filter(|a| a != "--bench").collect();
    let runs = args
        .iter()
        .position(|a| a == "--runs")
        .and_then(|i| args.get(i + 1))
        .and_then(|n| n.parse().ok())
        .unwrap_or(5);
    let mut sources: Vec<std::path::PathBuf> = args
        .iter()
        .filter(|a| a.ends_with(".blocks"))
        .map(std::path::PathBuf::from)
        .collect();
    if sources.is_empty() {
        for dir in crate::scaling::fixture_dirs() {
            sources.extend(crate::scaling::blocks_in(&dir));
        }
    }
    let functions = load::functions();
    for source in sources {
        let name = source.file_stem().unwrap().to_string_lossy().into_owned();
        let Ok(text) = std::fs::read_to_string(&source) else {
            continue;
        };
        let Ok(book) = Book::parse(&text) else {
            eprintln!("{name}: doesn't parse");
            continue;
        };
        let mut doc = load::load(&book, &functions).doc;
        doc.recalc(&functions);
        let blocks_bytes = text.len();
        let (save_ms, plain) = timed(runs, || save(&doc, &functions, false, &KeptFile::default()));
        let (save_results_ms, with) = timed(runs, || save(&doc, &functions, true, &KeptFile::default()));
        let (open_ms, _) = timed(runs, || open(&plain.bytes, &functions).unwrap());
        let (open_results_ms, opened) = timed(runs, || open(&with.bytes, &functions).unwrap());
        let mut chunks = String::new();
        if let Ok(framed) = crate::file::container::frame(&with.bytes) {
            for chunk in &framed.chunks {
                chunks.push_str(&format!(
                    "\"{}\":{},",
                    String::from_utf8_lossy(&chunk.tag),
                    chunk.stored.len()
                ));
            }
            chunks.pop();
        }
        println!(
            "{{\"workbook\":\"{name}\",\"formulas\":{},\"blocks_text\":{blocks_bytes},\"file\":{},\"file_with_results\":{},\"save_ms\":{save_ms:.2},\"save_with_results_ms\":{save_results_ms:.2},\"open_ms\":{open_ms:.2},\"open_with_results_ms\":{open_results_ms:.2},\"results_used\":{},\"chunks\":{{{chunks}}}}}",
            book.formulas(),
            plain.bytes.len(),
            with.bytes.len(),
            opened.2.results == 1,
        );
    }
}

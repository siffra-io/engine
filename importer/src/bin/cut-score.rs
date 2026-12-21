//! Scores the cut against DECO's hand-marked tables (step 3): precision and
//! recall of tables, exact and at overlap 0.9, for the old cut and the new.
//!
//!     cut-score <rangeAnnotations.csv> <corpus folder> [--jobs <n>] [--misses <file>] [--dump <file>]
//!
//! DECO has no licence, so its annotations stay out of git: pass the path of
//! your own copy of `rangeAnnotations.csv`.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use grid_importer::regions::Box2;

/// One CSV line's fields, with quotes taken off.
fn fields(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                field.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => out.push(std::mem::take(&mut field)),
            c => field.push(c),
        }
    }
    out.push(field);
    out
}

fn area(b: &Box2) -> f64 {
    f64::from(b.rows.1 - b.rows.0 + 1) * f64::from(b.columns.1 - b.columns.0 + 1)
}

/// Overlap as intersection over union.
fn overlap(a: &Box2, b: &Box2) -> f64 {
    let rows = (a.rows.0.max(b.rows.0), a.rows.1.min(b.rows.1));
    let columns = (a.columns.0.max(b.columns.0), a.columns.1.min(b.columns.1));
    if rows.0 > rows.1 || columns.0 > columns.1 {
        return 0.0;
    }
    let shared = area(&Box2 { rows, columns });
    shared / (area(a) + area(b) - shared)
}

/// A block that could be a table: two rows and two columns at least.
fn candidate(b: &Box2) -> bool {
    b.rows.1 > b.rows.0 && b.columns.1 > b.columns.0
}

#[derive(Default, Clone, Copy)]
struct Score {
    /// DECO tables, and those one block matches exactly or at 0.9.
    tables: usize,
    found_exact: usize,
    found_close: usize,
    /// Candidate blocks, and those matching a DECO table exactly or at 0.9.
    blocks: usize,
    right_exact: usize,
    right_close: usize,
}

impl Score {
    fn add(&mut self, deco: &[Box2], ours: &[Box2]) {
        let ours: Vec<&Box2> = ours.iter().filter(|b| candidate(b)).collect();
        self.tables += deco.len();
        self.blocks += ours.len();
        for t in deco {
            self.found_exact += usize::from(ours.contains(&t));
            self.found_close += usize::from(ours.iter().any(|b| overlap(b, t) >= 0.9));
        }
        for b in &ours {
            self.right_exact += usize::from(deco.iter().any(|t| t == *b));
            self.right_close += usize::from(deco.iter().any(|t| overlap(b, t) >= 0.9));
        }
    }

    fn line(&self, title: &str) -> String {
        let p = |a: usize, b: usize| {
            if b == 0 {
                0.0
            } else {
                100.0 * a as f64 / b as f64
            }
        };
        format!(
            "{title:<9} exact: precision {:5.1}%  recall {:5.1}%   overlap 0.9: precision {:5.1}%  recall {:5.1}%   ({} blocks of 2x2 or more)",
            p(self.right_exact, self.blocks),
            p(self.found_exact, self.tables),
            p(self.right_close, self.blocks),
            p(self.found_close, self.tables),
            self.blocks
        )
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Some(csv), Some(corpus)) = (args.first(), args.get(1)) else {
        eprintln!(
            "usage: cut-score <rangeAnnotations.csv> <corpus folder> [--jobs <n>] [--misses <file>] [--dump <file>]"
        );
        std::process::exit(2);
    };
    let flag = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
    };
    let jobs: usize = flag("--jobs").and_then(|n| n.parse().ok()).unwrap_or(4);
    let text = std::fs::read_to_string(csv).expect("annotations");
    // File, then sheet, then its tables.
    let mut deco: BTreeMap<String, BTreeMap<String, Vec<Box2>>> = BTreeMap::new();
    for line in text.lines().skip(1) {
        let f = fields(line);
        if f.len() < 11 || f[4] != "Table" {
            continue;
        }
        let n = |i: usize| f[i].parse::<u32>().unwrap_or(0);
        deco.entry(f[0].clone())
            .or_default()
            .entry(f[1].clone())
            .or_default()
            .push(Box2 {
                rows: (n(8), n(10)),
                columns: (n(7), n(9)),
            });
    }
    let files: Vec<(&String, &BTreeMap<String, Vec<Box2>>)> = deco.iter().collect();
    let next = AtomicUsize::new(0);
    let dump = Mutex::new(Vec::<String>::new());
    let scores = Mutex::new((
        Score::default(),
        Score::default(),
        Score::default(),
        0usize,
        Vec::<String>::new(),
    ));
    std::thread::scope(|scope| {
        for _ in 0..jobs {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&(file, sheets)) = files.get(i) else {
                        break;
                    };
                    let Ok(bytes) = std::fs::read(format!("{corpus}/{file}")) else {
                        scores.lock().unwrap().3 += 1;
                        continue;
                    };
                    let Ok(Ok(cut)) = std::panic::catch_unwind(|| grid_importer::cuts(&bytes))
                    else {
                        scores.lock().unwrap().3 += 1;
                        continue;
                    };
                    let mut s = scores.lock().unwrap();
                    for (sheet, tables) in sheets {
                        let Some(c) = cut.iter().find(|c| &c.sheet == sheet) else {
                            continue;
                        };
                        let (old, new) = (&c.old, &c.new);
                        let show = |list: &[Box2]| {
                            list.iter()
                                .map(|b| {
                                    format!(
                                        "[{},{},{},{}]",
                                        b.rows.0, b.rows.1, b.columns.0, b.columns.1
                                    )
                                })
                                .collect::<Vec<_>>()
                                .join(",")
                        };
                        dump.lock().unwrap().push(format!(
                            "{{\"key\":{},\"new\":[{}],\"shaped\":[{}]}}",
                            grid_importer::report::json(&format!("{file}|{sheet}")),
                            show(new),
                            show(&c.before_reads)
                        ));
                        s.0.add(tables, old);
                        s.1.add(tables, &c.before_reads);
                        s.2.add(tables, new);
                        for t in tables {
                            if !new.iter().any(|b| overlap(b, t) >= 0.9) {
                                let near = new
                                    .iter()
                                    .max_by(|a, b| overlap(a, t).total_cmp(&overlap(b, t)))
                                    .map(|b| format!("{b:?} ({:.2})", overlap(b, t)))
                                    .unwrap_or_default();
                                s.4.push(format!("{file} | {sheet} | DECO {t:?} | nearest {near}"));
                            }
                        }
                    }
                }
            });
        }
    });
    let (old, shaped, new, unread, misses) = scores.into_inner().unwrap();
    println!(
        "DECO: {} files, {} tables ({} files not read)",
        files.len(),
        new.tables,
        unread
    );
    println!("{}", old.line("Old cut"));
    println!("{}", shaped.line("Passes 1-4"));
    println!("{}", new.line("New cut"));
    if let Some(path) = flag("--dump") {
        std::fs::write(path, dump.into_inner().unwrap().join("\n")).expect("dump written");
    }
    if let Some(path) = flag("--misses") {
        std::fs::write(path, misses.join("\n")).expect("misses written");
    }
}

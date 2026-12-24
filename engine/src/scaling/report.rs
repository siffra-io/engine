//! The scaling report: per source and action, the time at each size, the
//! ratio for each 10x step and the growth exponent (the least-squares slope
//! of log time over log size). About 10x a step (exponent 1) is linear; 30x
//! or more (exponent about 1.5) is marked as growing too fast.

use std::collections::BTreeMap;
use std::fmt::Write as _;

/// A step ratio from which growth counts as too fast.
const TOO_FAST: f64 = 30.0;
/// Below this many microseconds a time is too small to judge growth by.
const NOISE_US: f64 = 200.0;

/// One field of a flat JSON line, as text (quotes taken off).
pub(crate) fn field(line: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\":");
    let start = line.find(&needle)? + needle.len();
    let rest = &line[start..];
    if let Some(quoted) = rest.strip_prefix('"') {
        return quoted.find('"').map(|end| quoted[..end].to_string());
    }
    let end = rest.find([',', '}']).unwrap_or(rest.len());
    Some(rest[..end].to_string())
}

fn number(line: &str, key: &str) -> Option<f64> {
    field(line, key)?.parse().ok()
}

pub(crate) fn time(us: f64) -> String {
    if us >= 1e6 {
        format!("{:.2} s", us / 1e6)
    } else if us >= 1e3 {
        format!("{:.1} ms", us / 1e3)
    } else {
        format!("{us:.0} µs")
    }
}

fn bytes(b: f64) -> String {
    if b >= 1e6 {
        format!("{:.1} MB", b / 1e6)
    } else {
        format!("{:.0} KB", b / 1e3)
    }
}

/// The least-squares slope of log y over log x.
pub(crate) fn exponent(points: &[(f64, f64)]) -> Option<f64> {
    let points: Vec<(f64, f64)> = points
        .iter()
        .filter(|p| p.0 > 0.0 && p.1 > 0.0)
        .map(|p| (p.0.ln(), p.1.ln()))
        .collect();
    if points.len() < 2 {
        return None;
    }
    let n = points.len() as f64;
    let (mx, my) = (
        points.iter().map(|p| p.0).sum::<f64>() / n,
        points.iter().map(|p| p.1).sum::<f64>() / n,
    );
    let (mut num, mut den) = (0.0, 0.0);
    for (x, y) in &points {
        num += (x - mx) * (y - my);
        den += (x - mx) * (x - mx);
    }
    (den > 0.0).then_some(num / den)
}

/// The markdown report.
pub(crate) fn table(lines: &[String], sizes: &[usize]) -> String {
    // source -> action -> size -> line
    let mut by: BTreeMap<String, BTreeMap<String, BTreeMap<usize, &String>>> = BTreeMap::new();
    let mut order: Vec<String> = Vec::new();
    for line in lines {
        let (Some(source), Some(action)) = (field(line, "source"), field(line, "action")) else {
            continue;
        };
        let size = sizes
            .iter()
            .copied()
            .find(|&s| {
                field(line, "n")
                    .and_then(|n| n.parse::<usize>().ok())
                    .is_some_and(|n| n.abs_diff(s) * 10 < s)
            })
            .or_else(|| field(line, "n").and_then(|n| n.parse().ok()))
            .unwrap_or(0);
        if !order.contains(&source) {
            order.push(source.clone());
        }
        by.entry(source)
            .or_default()
            .entry(action)
            .or_default()
            .insert(size, line);
    }
    let mut out = String::new();
    let mut fast = Vec::new();
    let heads: Vec<String> = sizes.iter().map(|s| format!("{s}")).collect();
    let steps: Vec<String> = sizes.windows(2).map(|w| format!("×{}→{}", w[0], w[1])).collect();
    for source in &order {
        let actions = &by[source];
        let _ = writeln!(out, "\n### {source}\n");
        let _ = writeln!(
            out,
            "| action | {} | {} | exponent | count at largest |",
            heads.join(" | "),
            steps.join(" | ")
        );
        let _ = writeln!(
            out,
            "|---|{}|{}|---|---|",
            "---|".repeat(sizes.len()).trim_end_matches('|'),
            "---|".repeat(steps.len()).trim_end_matches('|')
        );
        for action in super::actions::ACTIONS.iter().copied().chain(["memory"]) {
            let key = if action == "memory" { "load" } else { action };
            let Some(at) = actions.get(key) else { continue };
            let value = |line: &String| {
                if action == "memory" {
                    number(line, "bytes")
                } else {
                    number(line, "median_us")
                }
            };
            let mut cells = Vec::new();
            let mut points = Vec::new();
            for &s in sizes {
                match at.get(&s) {
                    Some(line) if field(line, "failed").is_some() => {
                        cells.push(format!("fail ({})", field(line, "failed").unwrap_or_default()))
                    }
                    Some(line) => {
                        let v = value(line).unwrap_or(0.0);
                        let n = number(line, "n").unwrap_or(s as f64);
                        points.push((n, v));
                        cells.push(if action == "memory" { bytes(v) } else { time(v) });
                    }
                    None => cells.push("–".into()),
                }
            }
            let mut ratios = Vec::new();
            for w in sizes.windows(2) {
                let get = |s: usize| {
                    at.get(&s)
                        .and_then(|l| value(l))
                        .filter(|_| at.get(&s).is_some_and(|l| field(l, "failed").is_none()))
                };
                match (get(w[0]), get(w[1])) {
                    (Some(a), Some(b)) if a > 0.0 => {
                        let r = b / a;
                        let flag = r >= TOO_FAST && (action == "memory" || b >= NOISE_US);
                        if flag {
                            fast.push(format!("{source} {action} {}→{}: ×{r:.0}", w[0], w[1]));
                        }
                        ratios.push(format!(
                            "{}{r:.1}{}",
                            if flag { "**" } else { "" },
                            if flag { "**" } else { "" }
                        ));
                    }
                    _ => ratios.push("–".into()),
                }
            }
            let slope = exponent(&points).map_or("–".into(), |e| format!("{e:.2}"));
            let count = sizes
                .iter()
                .rev()
                .find_map(|s| at.get(s).and_then(|l| number(l, "count")))
                .map_or("–".into(), |c| format!("{c:.0}"));
            let _ = writeln!(
                out,
                "| {action} | {} | {} | {slope} | {count} |",
                cells.join(" | "),
                ratios.join(" | ")
            );
        }
    }
    let mut head = String::from("## Growing too fast (×30 or more for a 10x step, at 200 µs or more)\n\n");
    if fast.is_empty() {
        head.push_str("None.\n");
    }
    for f in &fast {
        let _ = writeln!(head, "- {f}");
    }
    head + &out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_fields_and_slopes() {
        let line = r#"{"source":"a","n":100,"action":"cell","median_us":12.5}"#;
        assert_eq!(field(line, "source").as_deref(), Some("a"));
        assert_eq!(number(line, "median_us"), Some(12.5));
        let linear = exponent(&[(100.0, 1.0), (1000.0, 10.0), (10000.0, 100.0)]).unwrap();
        assert!((linear - 1.0).abs() < 1e-9);
    }
}

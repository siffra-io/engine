//! The synthetic sheets, the same seven as the graph harness (its
//! `src/sheets.rs`), written as formula text so they load through the real compiler. Each is built from a
//! fixed seed for an exact formula count.

use super::book::{Book, BookBlock, CellContent};

pub(crate) const NAMES: [&str; 7] = ["mixed", "running", "sliding", "wide", "whole", "messy", "blocks"];

pub(crate) struct Seeded(u64);

impl Seeded {
    pub(crate) fn new(seed: u64) -> Seeded {
        Seeded(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    pub(crate) fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    /// lo..=hi
    pub(crate) fn range(&mut self, lo: u32, hi: u32) -> u32 {
        lo + (self.next() % (u64::from(hi.max(lo) - lo) + 1)) as u32
    }
    pub(crate) fn chance(&mut self, percent: u32) -> bool {
        self.range(0, 99) < percent
    }
}

/// `A`, `B`, …, `AA` for a 0-based column.
pub(crate) fn letters(mut column: u32) -> String {
    let mut out = Vec::new();
    column += 1;
    while column > 0 {
        out.push(b'A' + ((column - 1) % 26) as u8);
        column = (column - 1) / 26;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

/// A cell's text, with `$` where fixed.
pub(crate) fn cell(row: u32, column: u32, row_fixed: bool, column_fixed: bool) -> String {
    format!(
        "{}{}{}{}",
        if column_fixed { "$" } else { "" },
        letters(column),
        if row_fixed { "$" } else { "" },
        row + 1
    )
}

/// A range's text: rows and columns, with which ends are fixed (top, bottom,
/// left, right).
fn range(rows: (u32, u32), columns: (u32, u32), fixed: [bool; 4]) -> String {
    format!(
        "{}:{}",
        cell(rows.0, columns.0, fixed[0], fixed[2]),
        cell(rows.1, columns.1, fixed[1], fixed[3])
    )
}

fn grid(name: &str) -> BookBlock {
    BookBlock {
        name: name.to_string(),
        rows: 1,
        columns: 1,
        cells: Vec::new(),
    }
}

/// Values in `columns` for `rows`, then the block's size.
fn data(block: &mut BookBlock, rows: u32, columns: u32) {
    for row in 0..rows {
        for column in 0..columns {
            block
                .cells
                .push((row, column, CellContent::Number(f64::from(row % 97 + column))));
        }
    }
}

fn formula(block: &mut BookBlock, row: u32, column: u32, text: String) {
    block.cells.push((row, column, CellContent::Formula(text)));
}

fn finish(mut block: BookBlock) -> BookBlock {
    block.cells.sort_by_key(|c| (c.0, c.1));
    block.rows = block.cells.iter().map(|c| c.0 + 1).max().unwrap_or(1);
    block.columns = block.cells.iter().map(|c| c.1 + 1).max().unwrap_or(1);
    block
}

pub(crate) fn make(name: &str, n: u32) -> Option<Book> {
    let blocks = match name {
        "mixed" => vec![mixed(n, "Sheet", 20, 20, &mut Seeded::new(1), &[])],
        "running" => {
            let mut b = grid("Sheet");
            data(&mut b, n, 1);
            for row in 0..n {
                formula(
                    &mut b,
                    row,
                    1,
                    format!("=SUM({})", range((0, row), (0, 0), [true, false, false, false])),
                );
            }
            vec![finish(b)]
        }
        "sliding" => {
            let mut b = grid("Sheet");
            data(&mut b, n + 2, 1);
            for row in 2..n + 2 {
                formula(
                    &mut b,
                    row,
                    1,
                    format!("=SUM({})", range((row - 2, row), (0, 0), [false; 4])),
                );
            }
            vec![finish(b)]
        }
        "wide" => {
            let mut rng = Seeded::new(4);
            let mut b = grid("Sheet");
            let (cols, fcols) = (60, 10);
            let rows = n.div_ceil(fcols);
            data(&mut b, 3, cols);
            for column in cols..cols + fcols {
                let w = rng.range(20, 50);
                let c0 = rng.range(0, cols - w);
                let h = rng.range(1, 3);
                for row in 0..rows {
                    let r = range((0, h - 1), (c0, c0 + w - 1), [false, false, true, true]);
                    formula(&mut b, row + 3, column, format!("=SUM({r})"));
                }
            }
            vec![finish(b)]
        }
        "whole" => {
            let mut b = grid("Sheet");
            let pairs = 10;
            let rows = n.div_ceil(pairs);
            for p in 0..pairs {
                for row in 0..rows {
                    b.cells.push((row, 2 * p, CellContent::Number(f64::from(row % 13 + 1))));
                    let col = letters(2 * p);
                    formula(
                        &mut b,
                        row,
                        2 * p + 1,
                        format!("={}/SUM({col}:{col})", cell(row, 2 * p, false, false)),
                    );
                }
            }
            vec![finish(b)]
        }
        "messy" => vec![messy(n)],
        "blocks" => blocks(n),
        _ => return None,
    };
    Some(Book { blocks })
}

/// A reference for a fill in `column` starting at `row`: mostly short
/// ranges, some cells, some tall, some wide, reading data columns and formula
/// columns to the left, so the sheet has chains but no cycles.
fn template(rng: &mut Seeded, row: u32, column: u32, data: u32) -> String {
    let c0 = rng.range(0, column - 1);
    let roll = rng.range(0, 99);
    if roll < 10 {
        let up = rng.range(0, 3.min(row));
        let fixed = rng.chance(20);
        return cell(row - up, c0, false, fixed);
    }
    let (h, w) = if roll < 80 {
        (rng.range(1, 20), rng.range(1, 3))
    } else if roll < 90 {
        (rng.range(1_000, 100_000), 1)
    } else {
        (rng.range(1, 3), rng.range(5, 20))
    };
    let top = row.saturating_sub(h - 1);
    let c0 = c0.min(column.saturating_sub(w)).min(data.max(column) - 1);
    let c1 = (c0 + w - 1).min(column - 1);
    let fixed = match rng.range(0, 3) {
        0 => [false; 4],
        1 => [true, false, false, false],
        2 => [true, true, false, false],
        _ => [false, false, true, true],
    };
    range((top, row), (c0, c1), fixed)
}

/// Writes one fill: the template's references moved down row by row.
fn fill(block: &mut BookBlock, column: u32, row: u32, count: u32, make: &mut dyn FnMut(u32) -> String) {
    for at in row..row + count {
        formula(block, at, column, make(at));
    }
}

fn mixed(
    n: u32,
    name: &str,
    data_columns: u32,
    formula_columns: u32,
    rng: &mut Seeded,
    sources: &[String],
) -> BookBlock {
    let mut b = grid(name);
    let rows = n.div_ceil(formula_columns);
    data(&mut b, rows, data_columns);
    for column in data_columns..data_columns + formula_columns {
        let mut row = 0;
        while row < rows {
            let len = rng.range(10, 1_000).min(rows - row);
            // Each fill's references are fixed in shape: draw them at the
            // fill's first row and move relative ends down with each row.
            let shapes: Vec<(u64, u32)> = (0..rng.range(1, 3)).map(|_| (rng.next(), row)).collect();
            let source = (!sources.is_empty() && rng.chance(60))
                .then(|| sources[rng.range(0, sources.len() as u32 - 1) as usize].clone());
            let kind = rng.range(0, 9);
            let target_column = rng.range(0, data_columns + formula_columns - 1);
            fill(&mut b, column, row, len, &mut |at| {
                let refs: Vec<String> = shapes
                    .iter()
                    .map(|&(seed, first)| {
                        let mut r = Seeded::new(seed);
                        let text = template(&mut r, first, column, data_columns);
                        shift_text(&text, at - first)
                    })
                    .collect();
                let mut text = format!("=SUM({})", refs.join(","));
                if let Some(source) = &source {
                    let quoted = format!("'{source}'");
                    let c = letters(target_column);
                    let outside = match kind {
                        0..4 => format!("{quoted}!{}", cell(at, target_column, false, false)),
                        4..6 => format!("{quoted}!$A$1"),
                        6..8 => format!(
                            "{quoted}!{}",
                            range((at.saturating_sub(4), at), (target_column, target_column), [false; 4])
                        ),
                        8 => format!("{quoted}!{c}:{c}"),
                        _ => format!("{quoted}.data"),
                    };
                    text = format!("{text}+SUM({outside})");
                }
                text
            });
            row += len;
        }
    }
    finish(b)
}

/// Moves every relative row in reference text down by `by`.
fn shift_text(text: &str, by: u32) -> String {
    if by == 0 {
        return text.to_string();
    }
    let mut out = String::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if c.is_ascii_digit() && i > 0 && bytes[i - 1] != b'$' && !bytes[i - 1].is_ascii_digit() {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            let row: u32 = text[start..i].parse().unwrap_or(1);
            out.push_str(&(row + by).to_string());
            continue;
        }
        out.push(c as char);
        i += 1;
    }
    out
}

/// Hand-typed: formulas at random cells, one to four random references
/// each, all reading rows above, no fills.
fn messy(n: u32) -> BookBlock {
    let mut rng = Seeded::new(6);
    let mut b = grid("Sheet");
    let cols = 50u32;
    let rows = (n / 10).max(100) * 2;
    let mut taken = std::collections::HashSet::new();
    let mut count = 0;
    while count < n {
        let (row, col) = (rng.range(1, rows - 1), rng.range(0, cols - 1));
        if !taken.insert((row, col)) {
            continue;
        }
        let refs: Vec<String> = (0..rng.range(1, 4))
            .map(|_| {
                let bottom = rng.range(0, row - 1);
                let c0 = rng.range(0, cols - 1);
                match rng.range(0, 99) {
                    0..45 => cell(bottom, c0, rng.chance(50), rng.chance(50)),
                    45..95 => {
                        let h = rng.range(1, 200.min(bottom + 1));
                        let w = rng.range(1, 6.min(cols - c0));
                        let f = [rng.chance(50), rng.chance(50), rng.chance(50), rng.chance(50)];
                        range((bottom + 1 - h, bottom), (c0, c0 + w - 1), f)
                    }
                    _ => format!("{0}:{0}", letters(c0)),
                }
            })
            .collect();
        formula(&mut b, row, col, format!("=SUM({})", refs.join(",")));
        count += 1;
    }
    // Values in the cells nobody holds a formula in, one in three.
    for row in 0..rows {
        for column in 0..cols {
            if !taken.contains(&(row, column)) && (row + column) % 3 == 0 {
                b.cells.push((row, column, CellContent::Number(f64::from(row % 31))));
            }
        }
    }
    finish(b)
}

/// About 50 blocks reading each other: each has its own fills and reads
/// cells, columns, ranges or the whole Grid of up to three earlier blocks.
fn blocks(n: u32) -> Vec<BookBlock> {
    let mut rng = Seeded::new(7);
    let count = 50u32;
    let per = n.div_ceil(count);
    let mut names: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for b in 0..count {
        let sources: Vec<String> = if b == 0 {
            Vec::new()
        } else {
            (0..rng.range(1, 3))
                .map(|_| names[rng.range(0, b - 1) as usize].clone())
                .collect()
        };
        let name = format!("Part {}", b + 1);
        out.push(mixed(per, &name, 6, 6, &mut rng, &sources));
        names.push(name);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sheet_has_its_count() {
        for name in NAMES {
            let book = make(name, 1_000).unwrap();
            let n = book.formulas();
            assert!((1_000..1_250).contains(&n), "{name}: {n}");
        }
        assert_eq!(shift_text("$A$1:B3", 2), "$A$1:B5");
    }
}

//! Probe: one Grid with cells and formulas, and what the engine answers.
//!   probe 'A1=5' 'A2="x"' 'B1:=A1&A2' ...
//! `X=` sets a value (number, "text", TRUE/FALSE, d:days for a Date,
//! t:ms Time, dt:ms DateTime), `X:=` a formula. Prints every formula's result.
use grid_importer::engine::Session;
use grid_importer::wire::{Block, Op, Value};

fn cell(a: &str) -> (u32, u32) {
    let letters: String = a.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
    let row: u32 = a[letters.len()..].parse().unwrap();
    let mut col = 0;
    for c in letters.chars() {
        col = col * 26 + (c as u32 - 'A' as u32 + 1);
    }
    (row - 1, col - 1)
}

fn main() {
    let mut s = Session::new();
    let ids = s
        .apply(&[
            Op::AddBlock,
            Op::RenameBlock {
                block: Block::New(0),
                name: "Probe".into(),
            },
            Op::MakeGrid {
                block: Block::New(0),
            },
        ])
        .expect("block");
    let b = Block::Id(ids[0]);
    let mut formulas = Vec::new();
    for arg in std::env::args().skip(1) {
        if let Some((at, f)) = arg.split_once(":=") {
            let (row, column) = cell(at);
            formulas.push((at.to_string(), row, column, f.to_string()));
            if let Err(e) = s.apply(&[Op::SetFormula {
                block: b,
                row,
                column,
                text: format!("={f}"),
            }]) {
                println!("{at} refused: {}", e.name());
            }
        } else if let Some((at, v)) = arg.split_once('=') {
            let (row, column) = cell(at);
            let value = if let Some(t) = v.strip_prefix('"') {
                Value::Text(t.trim_end_matches('"').into())
            } else if v == "TRUE" || v == "FALSE" {
                Value::Boolean(v == "TRUE")
            } else if let Some(d) = v.strip_prefix("d:") {
                Value::Date(d.parse().unwrap())
            } else if let Some(d) = v.strip_prefix("dt:") {
                Value::DateTime(d.parse().unwrap())
            } else if let Some(d) = v.strip_prefix("t:") {
                Value::Time(d.parse().unwrap())
            } else {
                Value::Number(v.parse().unwrap())
            };
            s.apply(&[Op::SetValue {
                block: b,
                row,
                column,
                value,
            }])
            .expect("value");
        }
    }
    let (cells, whys) = s.cells(ids[0], 64, 26).expect("cells");
    for (at, row, column, f) in formulas {
        let v = cells
            .iter()
            .find(|c| c.0 == row && c.1 == column)
            .map(|c| format!("{:?}", c.2))
            .unwrap_or("Empty".into());
        println!("{at} ={f}  ->  {v}");
    }
    for w in whys {
        let column = char::from(b'A' + w.column as u8);
        println!("  why {column}{}: {:?} {}", w.row + 1, w.function, w.code);
    }
}

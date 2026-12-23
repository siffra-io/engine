//! R154: random moves of cells within and between two Grids, onto cells
//! nothing has ever read. Every value, a formula's result too, must be where
//! its cell went, the cells left behind blank, every result what a fresh
//! recalculation gives, and undoing every move gives the first document.
//!
//! R239: two Tables have a calculated field that reads the Grids, one of them
//! with no rows. The first one's results never change, and a row added to
//! the other after the moves gives what it would have given before them.
//! `MOVE_FUZZ=<documents>` runs more.

use std::collections::BTreeMap;

use super::fingerprint::fingerprint;
use super::line_validations::{check, rule};
use super::undo_fuzz::Random;
use super::wire::Page;
use crate::*;

const SIZE: u32 = 6;
const STEPS: u32 = 10;

fn letter(column: u32) -> char {
    char::from(b'A' + column as u8)
}

/// A reference to a random cell of the first `SIZE` rows, in one of the
/// two Grids, with `$` here and there.
fn reference(random: &mut Random, other: &str) -> String {
    let (row, column) = (
        random.below(u64::from(SIZE)) as u32,
        random.below(u64::from(SIZE)) as u32,
    );
    let fixed = |random: &mut Random| if random.chance(3) { "$" } else { "" };
    let prefix = if random.chance(3) {
        format!("{other}!")
    } else {
        String::new()
    };
    format!(
        "{prefix}{}{}{}{}",
        fixed(random),
        letter(column),
        fixed(random),
        row + 1
    )
}

fn shown(page: &Page, block: BlockId, row: u32, column: u32) -> String {
    match page.engine.document().result(&page.cell(block, row, column)) {
        Ok(computed) => match computed.value {
            Value::Literal(Literal::Number(n)) => n.to_string(),
            Value::Error(error) => error.kind.model_name().to_string(),
            Value::Empty => String::new(),
            other => format!("{other:?}"),
        },
        Err(_) => String::new(),
    }
}

/// A cell's value and its check.
fn seen(page: &Page, block: BlockId, row: u32, column: u32) -> String {
    let at = page.cell(block, row, column);
    // A line's rule stays with its line; a cell's own goes with the cell.
    let own = page
        .engine
        .document()
        .peek(&at)
        .is_some_and(|slot| slot.validation.is_some());
    let check = if own { check(page, &at) } else { String::new() };
    format!("{} {check}", shown(page, block, row, column))
}

fn document(random: &mut Random) -> (Page, [BlockId; 2]) {
    let mut page = Page::new();
    let blocks = [page.grid("One", &[]), page.grid("Two", &[])];
    for (index, other) in [(0, "Two"), (1, "One")] {
        let mut operations = Vec::new();
        for row in 0..SIZE {
            for column in 0..SIZE {
                let at = page.cell(blocks[index], row, column);
                match random.below(5) {
                    0 | 1 => operations.push(Operation::SetValue {
                        at,
                        value: Value::number((random.below(9) + 1) as f64),
                    }),
                    2 => operations.push(Operation::SetFormula {
                        at,
                        text: format!("={}+{}*2", reference(random, other), reference(random, other)),
                    }),
                    _ => {}
                }
            }
        }
        page.apply(operations);
    }
    // Rules: some cells get one of two, measured from the checked cell; a
    // column of the first Grid gets one that reads one fixed cell.
    let rules: Vec<ValidationId> = (0..2)
        .map(|_| {
            let text = format!("={}", reference(random, "Two"));
            rule(&mut page, &[("allow", "decimal"), ("op", "at_least"), ("value", &text)])
        })
        .collect();
    let column = rule(
        &mut page,
        &[("allow", "decimal"), ("op", "at_most"), ("value", "=$C$2")],
    );
    let mut operations = Vec::new();
    for &block in &blocks {
        for row in 0..SIZE {
            for column in 0..SIZE {
                if random.chance(4) {
                    operations.push(Operation::SetValidation {
                        at: page.cell(block, row, column),
                        validation: Some(rules[random.below(2) as usize]),
                    });
                }
            }
        }
    }
    operations.push(Operation::SetLineValidation {
        at: Address::block(blocks[0]).then(Step::Key(page.engine.document_mut().keys.intern("data"))),
        axis: crate::lines::Axis::Columns,
        line: random.below(u64::from(SIZE)) as u32,
        validation: Some(column),
    });
    page.apply(operations);
    (page, blocks)
}

/// Two Tables, `Sums` with two rows and `Later` with none, whose field Total
/// is calculated from two random cells of the Grids.
fn tables(page: &mut Page, random: &mut Random) -> [Address; 2] {
    let text = format!("={}+{}*2", outside(random), outside(random));
    ["Sums", "Later"].map(|name| {
        let block = page.grid(name, &[]);
        let table = Address::block(block).then(Step::Key(page.data));
        let new = Table::new(&["Qty", "Total"]).unwrap();
        page.apply(vec![
            Operation::SetProperty {
                at: table.clone(),
                slot: Slot::new(new.into()),
            },
            Operation::SetFieldFormula {
                table: table.clone(),
                field: FieldId(1),
                text: Some(text.clone()),
            },
        ]);
        if name == "Sums" {
            page.apply(vec![add_row(&table), add_row(&table)]);
        }
        table
    })
}

/// A cell of one of the Grids, as another block names it.
fn outside(random: &mut Random) -> String {
    let block = ["One", "Two"][random.below(2) as usize];
    format!(
        "{block}!{}{}",
        letter(random.below(u64::from(SIZE)) as u32),
        random.below(u64::from(SIZE)) + 1
    )
}

fn add_row(table: &Address) -> Operation {
    Operation::InsertRows {
        table: table.clone(),
        at: 0,
        rows: vec![vec![Slot::empty(), Slot::empty()]],
    }
}

/// What a row's Total shows.
fn total(page: &Page, table: &Address, row: u32) -> String {
    let at = table.clone().then(Step::Field(FieldId(1), row));
    match page.engine.document().result(&at).map(|read| read.value) {
        Ok(Value::Error(error)) => error.kind.model_name().to_string(),
        other => format!("{other:?}"),
    }
}

fn run(seed: u64) {
    let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let (mut page, blocks) = document(&mut random);
    let [sums, later] = tables(&mut page, &mut random);
    let sum = total(&page, &sums, 0);
    let first = fingerprint(page.engine.document_mut());
    // Where each value is now, and what it shows.
    let mut values: BTreeMap<(BlockId, u32, u32), String> = BTreeMap::new();
    for &block in &blocks {
        for row in 0..SIZE {
            for column in 0..SIZE {
                values.insert((block, row, column), seen(&page, block, row, column));
            }
        }
    }
    let mut records = Vec::new();
    for step in 0..STEPS {
        let from = blocks[random.below(2) as usize];
        let to = blocks[random.below(2) as usize];
        // From anywhere a value is, onto a band no reference reaches.
        let places: Vec<(u32, u32)> = values
            .keys()
            .filter(|(block, _, _)| *block == from)
            .map(|&(_, row, column)| (row, column))
            .collect();
        let (top, left) = places[random.below(places.len() as u64) as usize];
        let rows = (top, top + random.below(3) as u32);
        let columns = (left, left + random.below(3) as u32);
        let at = (SIZE + 1 + 4 * step, random.below(4) as u32);
        let changes = page.apply(vec![Operation::MoveCells {
            from,
            rows,
            columns,
            to,
            at,
        }]);
        records.push(changes.record);
        let inside =
            |row: u32, column: u32| (rows.0..=rows.1).contains(&row) && (columns.0..=columns.1).contains(&column);
        values = values
            .into_iter()
            .map(|((block, row, column), value)| {
                if block == from && inside(row, column) {
                    ((to, at.0 + row - rows.0, at.1 + column - columns.0), value)
                } else {
                    ((block, row, column), value)
                }
            })
            .collect();
        for (&(block, row, column), want) in &values {
            let now = seen(&page, block, row, column);
            assert_eq!(&now, want, "seed {seed} step {step}: {block:?} ({row}, {column})");
        }
        for row in 0..2 {
            assert_eq!(
                total(&page, &sums, row),
                sum,
                "seed {seed} step {step}: a calculated cell"
            );
        }
        for row in rows.0..=rows.1 {
            for column in columns.0..=columns.1 {
                if !values.contains_key(&(from, row, column)) {
                    assert_eq!(
                        shown(&page, from, row, column),
                        "",
                        "seed {seed} step {step}: left behind"
                    );
                }
            }
        }
        let mut fresh = page.engine.document().clone();
        fresh.invalidate();
        fresh.recalc(&super::recalc::functions());
        assert_eq!(
            fingerprint(page.engine.document_mut()),
            fingerprint(&mut fresh),
            "seed {seed} step {step}: unlike a fresh recalculation"
        );
    }
    records.push(page.apply(vec![add_row(&later)]).record);
    assert_eq!(total(&page, &later, 0), sum, "seed {seed}: a row added after the moves");
    for record in records.into_iter().rev() {
        assert!(
            matches!(page.send(Request::Undo(record)), Reply::Undo(Ok(_))),
            "seed {seed}"
        );
    }
    assert_eq!(fingerprint(page.engine.document_mut()), first, "seed {seed}: undo");
}

#[test]
fn r154_random_moves_keep_every_value_where_its_cell_went() {
    let documents = std::env::var("MOVE_FUZZ")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(40);
    for seed in 0..documents {
        run(seed);
    }
}

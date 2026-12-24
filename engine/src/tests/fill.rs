//! R204: `fill` continues a rectangle of cells in one direction.
//! Every case goes through the byte API.
//!
//! The series cases follow Excel's AutoFill as documented and as known from
//! use; `reference/` holds no machine-captured fill cases yet.

use super::copy_block::{refused, same_as_fresh, text};
use super::fingerprint::fingerprint;
use super::undo_fuzz::Random;
use super::wire::Page;
use crate::list::List;
use crate::*;

/// A cell in the tests' notation: `5` a number, `=A1` a formula,
/// `d:2024-01-31` a date, `t:09:30` a time, `` a blank, else text.
fn operation(at: Address, input: &str) -> Option<Operation> {
    if input.is_empty() {
        return None;
    }
    if input.starts_with('=') {
        return Some(Operation::SetFormula {
            at,
            text: input.to_string(),
        });
    }
    let value = if let Some(date) = input.strip_prefix("d:") {
        let parts: Vec<i64> = date.split('-').map(|part| part.parse().unwrap()).collect();
        Value::Literal(Literal::Date(days_from_civil(parts[0], parts[1], parts[2]) as f64))
    } else if let Some(time) = input.strip_prefix("t:") {
        let parts: Vec<f64> = time.split(':').map(|part| part.parse().unwrap()).collect();
        Value::Literal(Literal::Time((parts[0] * 60.0 + parts[1]) * 60_000.0))
    } else if let Ok(n) = input.parse::<f64>() {
        Value::number(n)
    } else {
        Value::text(input)
    };
    Some(Operation::SetValue { at, value })
}

/// The cell at a position, back in the tests' notation.
fn shown(page: &mut Page, block: BlockId, row: u32, column: u32) -> String {
    let at = page.cell(block, row, column);
    let Some(slot) = page.engine.document().peek(&at) else {
        return String::new();
    };
    match &slot.input {
        Input::Formula(_) | Input::Text(_) => text(page, &at),
        Input::Value(Value::Literal(literal)) => match literal {
            Literal::Number(n) => format!("{n}"),
            Literal::Text(text) => text.to_string(),
            Literal::Date(days) => {
                let (year, month, day) = civil(*days as i64);
                format!("d:{year}-{month:02}-{day:02}")
            }
            Literal::Time(ms) => {
                let minutes = (*ms / 60_000.0) as i64;
                format!("t:{:02}:{:02}", minutes / 60, minutes % 60)
            }
            other => format!("{other:?}"),
        },
        Input::Value(Value::Empty) => String::new(),
        Input::Value(other) => format!("{other:?}"),
    }
}

fn fill(block: BlockId, rows: (u32, u32), columns: (u32, u32), to: FillTo, count: u32, mode: FillMode) -> Operation {
    Operation::Fill {
        block,
        rows,
        columns,
        to,
        count,
        mode,
    }
}

/// A Grid with `source` down column A from row `top`.
fn column(page: &mut Page, name: &str, top: u32, source: &[&str]) -> BlockId {
    let block = page.grid(name, &[]);
    let operations: Vec<Operation> = source
        .iter()
        .enumerate()
        .filter_map(|(index, input)| operation(page.cell(block, top + index as u32, 0), input))
        .collect();
    page.apply(operations);
    block
}

/// `source` down column A, filled `count` rows down: what the new rows hold.
fn down(source: &[&str], count: u32, mode: FillMode) -> Vec<String> {
    let mut page = Page::new();
    let block = column(&mut page, "Sheet", 0, source);
    let last = source.len() as u32 - 1;
    page.apply(vec![fill(block, (0, last), (0, 0), FillTo::Down, count, mode)]);
    // The source is as it was.
    for (index, input) in source.iter().enumerate() {
        assert_eq!(&shown(&mut page, block, index as u32, 0), input, "source {source:?}");
    }
    same_as_fresh(&mut page);
    (0..count)
        .map(|step| shown(&mut page, block, last + 1 + step, 0))
        .collect()
}

#[test]
fn r204_a_series_follows_excels_autofill() {
    let cases: &[(&[&str], &[&str])] = &[
        // Numbers: two or more follow their trend; one on its own repeats.
        (&["1", "2"], &["3", "4", "5"]),
        (&["2", "4"], &["6", "8", "10"]),
        (&["10", "8"], &["6", "4", "2", "0", "-2"]),
        (&["0.1", "0.2"], &["0.3", "0.4", "0.5"]),
        (
            &["1", "3", "4"],
            &["5.66666666666667", "7.16666666666667", "8.66666666666667"],
        ),
        (&["5", "5"], &["5", "5"]),
        (&["7"], &["7", "7", "7"]),
        // Dates: one goes on by a day, two by their step in days, or in
        // months when both fall on the same day of the month.
        (&["d:2024-01-30"], &["d:2024-01-31", "d:2024-02-01", "d:2024-02-02"]),
        (&["d:2024-01-01", "d:2024-01-08"], &["d:2024-01-15", "d:2024-01-22"]),
        (&["d:2024-01-15", "d:2024-02-15"], &["d:2024-03-15", "d:2024-04-15"]),
        (&["d:2023-12-31", "d:2024-01-31"], &["d:2024-02-29", "d:2024-03-31"]),
        (&["d:2024-01-31", "d:2024-03-31"], &["d:2024-05-31", "d:2024-07-31"]),
        (&["d:2023-02-01", "d:2024-02-01"], &["d:2025-02-01", "d:2026-02-01"]),
        (&["d:2024-01-31", "d:2024-02-28"], &["d:2024-03-27", "d:2024-04-24"]),
        // Times: one goes on by an hour, round midnight; two by their step.
        (&["t:09:00"], &["t:10:00", "t:11:00"]),
        (&["t:23:00"], &["t:00:00", "t:01:00"]),
        (&["t:09:00", "t:09:30"], &["t:10:00", "t:10:30"]),
        // A text with a number counts on.
        (&["Item 1"], &["Item 2", "Item 3"]),
        (&["Item 1", "Item 3"], &["Item 5", "Item 7"]),
        (&["Item 09"], &["Item 10", "Item 11"]),
        (&["1 Item"], &["2 Item", "3 Item"]),
        (&["1st"], &["2nd", "3rd", "4th"]),
        (&["Q1"], &["Q2", "Q3", "Q4", "Q1"]),
        (&["Qtr 3"], &["Qtr 4", "Qtr 1"]),
        // Month and day names go round their list, in the case given.
        (&["Jan"], &["Feb", "Mar"]),
        (&["Jan", "Mar"], &["May", "Jul"]),
        (&["Nov"], &["Dec", "Jan"]),
        (&["JAN"], &["FEB", "MAR"]),
        (&["january"], &["february"]),
        (&["December"], &["January", "February"]),
        (&["May"], &["Jun", "Jul"]),
        (&["May", "June"], &["July", "August"]),
        (&["Mon"], &["Tue", "Wed"]),
        (&["Sat"], &["Sun", "Mon"]),
        (&["Monday", "Wednesday"], &["Friday", "Sunday"]),
        // Anything else repeats.
        (&["abc"], &["abc", "abc"]),
        (&["abc", "def"], &["abc", "def", "abc"]),
        // Mixed: each cell keeps its own pattern by its place.
        (&["1", "2", "x"], &["3", "4", "x", "5", "6", "x"]),
        (&["1", "", "2", ""], &["3", "", "4", ""]),
        (&["Item 1", "5", "a"], &["Item 2", "5", "a", "Item 3"]),
        (&["Jan", "1", "Feb", "2"], &["Mar", "3", "Apr", "4"]),
        // A formula always copies, its relative parts counted again.
        (&["=B1*2"], &["=B2*2", "=B3*2"]),
        (&["1", "=A1+1"], &["1", "=A3+1", "1"]),
    ];
    for (source, want) in cases {
        let got = down(source, want.len() as u32, FillMode::Series);
        assert_eq!(&got, want, "source {source:?}");
    }
}

#[test]
fn r204_a_number_on_its_own_counts_up_only_when_asked() {
    assert_eq!(down(&["7"], 3, FillMode::Series), ["7", "7", "7"]);
    assert_eq!(down(&["7"], 3, FillMode::SeriesFromOne), ["8", "9", "10"]);
    // Asking changes nothing else.
    assert_eq!(down(&["1", "3"], 2, FillMode::SeriesFromOne), ["5", "7"]);
    assert_eq!(down(&["Jan"], 2, FillMode::SeriesFromOne), ["Feb", "Mar"]);
}

#[test]
fn r204_a_copy_fill_repeats_the_source() {
    assert_eq!(down(&["1", "2"], 5, FillMode::Copy), ["1", "2", "1", "2", "1"]);
    assert_eq!(down(&["Jan"], 2, FillMode::Copy), ["Jan", "Jan"]);
    assert_eq!(
        down(&["d:2024-01-30"], 2, FillMode::Copy),
        ["d:2024-01-30", "d:2024-01-30"]
    );
    assert_eq!(down(&["a", "", "=B1"], 4, FillMode::Copy), ["a", "", "=B4", "a"]);
}

#[test]
fn r204_up_and_left_run_the_series_backwards() {
    let mut page = Page::new();
    let block = column(&mut page, "Sheet", 3, &["1", "2"]);
    page.apply(vec![fill(block, (3, 4), (0, 0), FillTo::Up, 3, FillMode::Series)]);
    let above: Vec<String> = (0..3).map(|row| shown(&mut page, block, row, 0)).collect();
    assert_eq!(above, ["-2", "-1", "0"]);
    // A copy keeps the source's order: the cell next to the source is its
    // last.
    let block = column(&mut page, "Other", 3, &["a", "b"]);
    page.apply(vec![fill(block, (3, 4), (0, 0), FillTo::Up, 3, FillMode::Copy)]);
    let above: Vec<String> = (0..3).map(|row| shown(&mut page, block, row, 0)).collect();
    assert_eq!(above, ["b", "a", "b"]);
    // Along a row: right, then left of the same source.
    let block = page.grid("Row", &[(0, 3, "Jan"), (0, 4, "Feb"), (1, 3, "10"), (1, 4, "20")]);
    page.apply(vec![
        fill(block, (0, 1), (3, 4), FillTo::Right, 2, FillMode::Series),
        fill(block, (0, 1), (3, 4), FillTo::Left, 3, FillMode::Series),
    ]);
    let row =
        |page: &mut Page, row: u32| -> Vec<String> { (0..7).map(|column| shown(page, block, row, column)).collect() };
    assert_eq!(row(&mut page, 0), ["Oct", "Nov", "Dec", "Jan", "Feb", "Mar", "Apr"]);
    assert_eq!(row(&mut page, 1), ["-20", "-10", "0", "10", "20", "30", "40"]);
    // More rows up than there are answers out_of_range and changes nothing.
    let start = fingerprint(page.engine.document_mut());
    let error = refused(
        &mut page,
        vec![fill(block, (1, 1), (3, 4), FillTo::Up, 2, FillMode::Copy)],
    );
    assert_eq!(error, EngineError::OutOfRange);
    let error = refused(
        &mut page,
        vec![fill(block, (0, 1), (3, 4), FillTo::Left, 4, FillMode::Copy)],
    );
    assert_eq!(error, EngineError::OutOfRange);
    assert_eq!(fingerprint(page.engine.document_mut()), start);
    same_as_fresh(&mut page);
}

#[test]
fn r204_each_line_of_the_source_goes_on_by_itself_and_writes_over_what_is_there() {
    let mut page = Page::new();
    let block = page.grid(
        "Sheet",
        &[
            (0, 0, "1"),
            (1, 0, "2"),
            (0, 1, "Mon"),
            (1, 1, "Tue"),
            (0, 2, "=A1*10"),
            (1, 2, "=A2*10"),
            // In the way: written over, and cleared where the source is blank.
            (2, 0, "old"),
            (3, 3, "old"),
        ],
    );
    page.apply(vec![fill(block, (0, 1), (0, 3), FillTo::Down, 3, FillMode::Series)]);
    let rows: Vec<Vec<String>> = (2..5)
        .map(|row| (0..4).map(|column| shown(&mut page, block, row, column)).collect())
        .collect();
    assert_eq!(rows[0], ["3", "Wed", "=A3*10", ""]);
    assert_eq!(rows[1], ["4", "Thu", "=A4*10", ""]);
    assert_eq!(rows[2], ["5", "Fri", "=A5*10", ""]);
    let result = page.engine.document().result(&page.cell(block, 4, 2)).unwrap().value;
    assert!(matches!(result, Value::Literal(Literal::Number(n)) if n == 50.0));
    same_as_fresh(&mut page);
}

#[test]
fn r204_records_go_whole_and_a_fill_is_one_undo_step() {
    let mut page = Page::new();
    let block = column(&mut page, "Sheet", 0, &["1", "2"]);
    let a1 = page.cell(block, 0, 0);
    let mut fill_part = Object::new();
    fill_part.set("color", Slot::new(Value::text("#FFEE00"))).unwrap();
    page.apply(vec![
        Operation::AddStyle {
            look: LookParts {
                fill: Some(fill_part),
                ..LookParts::default()
            },
        },
        Operation::SetStyle {
            at: a1.clone(),
            style: Some(StyleId::made_by(0)),
        },
    ]);
    let style = page.engine.document().peek(&a1).unwrap().style;
    assert!(style.is_some());
    let start = fingerprint(page.engine.document_mut());
    let changes = page.apply(vec![fill(block, (0, 1), (0, 0), FillTo::Down, 4, FillMode::Series)]);
    assert!(changes.made.is_empty());
    // The look follows its cell's place in the source; the value goes on.
    let styles: Vec<bool> = (2..6)
        .map(|row| page.engine.document().peek(&page.cell(block, row, 0)).unwrap().style == style)
        .collect();
    assert_eq!(styles, [true, false, true, false]);
    assert_eq!(shown(&mut page, block, 5, 0), "6");
    let after = fingerprint(page.engine.document_mut());
    assert!(matches!(
        page.send(Request::Undo(changes.record.clone())),
        Reply::Undo(Ok(_))
    ));
    assert_eq!(fingerprint(page.engine.document_mut()), start);
    assert!(matches!(page.send(Request::Redo(changes.record)), Reply::Redo(Ok(_))));
    assert_eq!(fingerprint(page.engine.document_mut()), after);
    // No rows or columns to fill changes nothing.
    let nothing = page.apply(vec![fill(block, (0, 1), (0, 0), FillTo::Down, 0, FillMode::Series)]);
    assert_eq!(fingerprint(page.engine.document_mut()), after);
    assert!(nothing.changed.cells.is_empty());
}

#[test]
fn r204_a_list_is_filled_as_copy_cells_writes_one() {
    let mut page = Page::new();
    let list = List::from_slots(["Jan", "Feb"].map(|month| Slot::new(Value::text(month)))).unwrap();
    let new = BlockId::made_by(0);
    let data = page.engine.document_mut().keys.intern("data");
    let at = Address::block(new).then(Step::Key(data));
    let changes = page.apply(vec![
        Operation::AddBlock,
        Operation::SetProperty {
            at,
            slot: Slot::new(Value::from(list)),
        },
        Operation::RenameBlock {
            block: new,
            name: "Months".into(),
        },
    ]);
    let Made::Block(months) = changes.made[0] else { panic!() };
    // Items past the end are added (R149).
    page.apply(vec![fill(months, (0, 1), (0, 0), FillTo::Down, 3, FillMode::Series)]);
    let held = page
        .engine
        .document()
        .peek(&Address::block(months).then(Step::Key(data)));
    let Some(Value::List(list)) = held.as_ref().and_then(Slot::value) else {
        panic!("{held:?}")
    };
    let items: Vec<String> = list.iter().map(|slot| format!("{:?}", slot.value().unwrap())).collect();
    let want: Vec<String> = ["Jan", "Feb", "Mar", "Apr", "May"]
        .iter()
        .map(|month| format!("{:?}", Value::text(month)))
        .collect();
    assert_eq!(items, want);
    // A List has one column: nothing to fill sideways.
    let error = refused(
        &mut page,
        vec![fill(months, (0, 1), (0, 0), FillTo::Right, 1, FillMode::Copy)],
    );
    assert_eq!(error, EngineError::OutOfRange);
}

/// A source cell for the property test, with what it must go on as.
fn drawn(random: &mut Random) -> Vec<String> {
    let start = random.below(50) as i64 - 25;
    let step = random.below(9) as i64 - 4;
    let count = 2 + random.below(3) as i64;
    match random.below(4) {
        0 => (0..count).map(|index| format!("{}", start + step * index)).collect(),
        1 => (0..count)
            .map(|index| format!("Item {}", 100 + step.abs() * index))
            .collect(),
        2 => {
            let names = [
                "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
            ];
            (0..count)
                .map(|index| names[(start + step * index).rem_euclid(12) as usize].to_string())
                .collect()
        }
        _ => (0..count).map(|index| format!("x{}", index % 2)).collect(),
    }
}

#[test]
fn r204_a_fill_in_two_goes_is_the_fill_in_one() {
    for seed in 1..=150 {
        let mut random = Random(seed);
        let source = drawn(&mut random);
        let cells: Vec<&str> = source.iter().map(String::as_str).collect();
        let (first, second) = (1 + random.below(6) as u32, 1 + random.below(6) as u32);
        for mode in [FillMode::Series, FillMode::Copy] {
            let whole = down(&cells, first + second, mode);
            // The same, stopping part way and filling on from the same source.
            let mut page = Page::new();
            let block = column(&mut page, "Sheet", 0, &cells);
            let last = cells.len() as u32 - 1;
            let start = fingerprint(page.engine.document_mut());
            let one = page.apply(vec![fill(block, (0, last), (0, 0), FillTo::Down, first, mode)]);
            let part: Vec<String> = (0..first)
                .map(|step| shown(&mut page, block, last + 1 + step, 0))
                .collect();
            assert_eq!(part[..], whole[..first as usize], "seed {seed} {mode:?} {source:?}");
            // A series with an even step goes on from its longer self as
            // it does from the source. (`x0, x1, x0` has no even step.)
            if mode == FillMode::Series {
                page.apply(vec![fill(block, (0, last + first), (0, 0), FillTo::Down, second, mode)]);
                let all: Vec<String> = (0..first + second)
                    .map(|step| shown(&mut page, block, last + 1 + step, 0))
                    .collect();
                if !source[0].starts_with('x') {
                    assert_eq!(all, whole, "seed {seed} {source:?}");
                }
            }
            same_as_fresh(&mut page);
            // The fill is the same change each time, and one undo step.
            let mut page = Page::new();
            let block = column(&mut page, "Sheet", 0, &cells);
            let before = fingerprint(page.engine.document_mut());
            assert_eq!(before, start, "seed {seed}");
            let changes = page.apply(vec![fill(block, (0, last), (0, 0), FillTo::Down, first, mode)]);
            assert_eq!(changes.record, one.record, "seed {seed}");
            assert!(matches!(page.send(Request::Undo(changes.record)), Reply::Undo(Ok(_))));
            assert_eq!(fingerprint(page.engine.document_mut()), start, "seed {seed}");
        }
    }
}

/// A block whose `data` is `value`.
fn holding(page: &mut Page, name: &str, value: Value) -> BlockId {
    let block = BlockId::made_by(0);
    let data = page.engine.document_mut().keys.intern("data");
    let changes = page.apply(vec![
        Operation::AddBlock,
        Operation::SetProperty {
            at: Address::block(block).then(Step::Key(data)),
            slot: Slot::new(value),
        },
        Operation::RenameBlock {
            block,
            name: name.into(),
        },
    ]);
    let Made::Block(block) = changes.made[0] else { panic!() };
    block
}

/// GRID-251: the size is checked before any cell is written out, so a
/// damaged message can't use up the memory. Written out, 268 million rows are
/// tens of gigabytes: without the check this test doesn't end.
#[test]
fn r204_a_fill_that_is_too_big_is_refused_before_it_starts() {
    const HUGE: u32 = 1 << 28;
    let mut page = Page::new();
    let grid = column(&mut page, "Sheet", 0, &["1", "2"]);
    let slots = || ["Jan", "Feb"].map(|month| Slot::new(Value::text(month)));
    let list = holding(&mut page, "Months", Value::from(List::from_slots(slots()).unwrap()));
    let mut table = Table::new(&["Month"]).unwrap();
    for slot in slots() {
        table.insert_row(table.row_count(), vec![slot]).unwrap();
    }
    let table = holding(&mut page, "Year", Value::from(table));
    let start = fingerprint(page.engine.document_mut());
    for block in [grid, list, table] {
        for to in [FillTo::Down, FillTo::Right] {
            for count in [HUGE, u32::MAX] {
                let error = refused(
                    &mut page,
                    vec![fill(block, (0, 1), (0, 0), to, count, FillMode::Series)],
                );
                assert_eq!(error, EngineError::OutOfRange, "{to:?} {count}");
            }
        }
    }
    // One row past a Grid's last one.
    let past = crate::limits::GRID_ROWS - 1;
    let error = refused(
        &mut page,
        vec![fill(grid, (0, 1), (0, 0), FillTo::Down, past, FillMode::Copy)],
    );
    assert_eq!(error, EngineError::OutOfRange);
    assert_eq!(fingerprint(page.engine.document_mut()), start);
    // An Array takes what fits (R149), however much is asked for.
    let mut array = Array::new(4, 1).unwrap();
    array.set(0, 0, Slot::new(Value::number(1.0))).unwrap();
    array.set(1, 0, Slot::new(Value::number(2.0))).unwrap();
    let array = holding(&mut page, "Run", Value::from(array));
    page.apply(vec![fill(array, (0, 1), (0, 0), FillTo::Down, HUGE, FillMode::Series)]);
    let data = page.engine.document_mut().keys.intern("data");
    let held = page
        .engine
        .document()
        .peek(&Address::block(array).then(Step::Key(data)));
    let Some(Value::Array(array)) = held.as_ref().and_then(Slot::value) else {
        panic!("{held:?}")
    };
    let last = array.get(3, 0).and_then(Slot::value);
    assert_eq!(format!("{last:?}"), format!("{:?}", Some(&Value::number(4.0))));
    assert_eq!(array.rows(), 4);
}

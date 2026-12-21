//! The shared lookup groundwork, through the byte API with the
//! made-up functions in `lookup_functions.rs`: positional reads of Grid and
//! Table ranges and of Lists and Arrays, the shared search in every order,
//! and the reads of what corresponds to a match.

use super::wire::Page;
use crate::table::FieldId;
use crate::*;

fn evaluate(page: &mut Page, at: &Address, text: &str) -> Value {
    match page.ask(Asked::Evaluate {
        at: at.clone(),
        text: text.into(),
        overrides: Vec::new(),
    }) {
        Ok(Answer::Evaluate(answer)) => answer.value,
        other => panic!("{text}: {other:?}"),
    }
}

#[track_caller]
fn number(page: &mut Page, at: &Address, text: &str, expected: f64) {
    let value = evaluate(page, at, text);
    assert!(
        matches!(value, Value::Literal(Literal::Number(n)) if n == expected),
        "{text}: {value:?}, expected {expected}"
    );
}

#[track_caller]
fn error(page: &mut Page, at: &Address, text: &str, kind: ErrorKind) -> crate::value::ErrorValue {
    match evaluate(page, at, text) {
        Value::Error(error) if error.kind == kind => (*error).clone(),
        other => panic!("{text}: {other:?}, expected {kind:?}"),
    }
}

/// Sheet: A1:A6 keys (with B the values), F1 free for evaluating.
fn sheet(page: &mut Page) -> (BlockId, Address) {
    let block = page.grid(
        "Sheet",
        &[
            (0, 0, "apple"),
            (0, 1, "10"),
            (1, 0, "5"),
            (1, 1, "20"),
            (2, 0, "Banana"),
            (2, 1, "30"),
            (3, 0, "=2+3"),
            (3, 1, "40"),
            (5, 0, "banana"),
            (5, 1, "60"),
        ],
    );
    page.apply(vec![Operation::SetValue {
        at: page.cell(block, 4, 0),
        value: Value::text(""),
    }]);
    (block, page.cell(block, 0, 5))
}

#[test]
fn exact_keys_are_typed_and_case_folded() {
    let mut page = Page::new();
    let (block, at) = sheet(&mut page);
    // A2 holds Text "5"; A4's formula gives Number 5.
    page.apply(vec![Operation::SetValue {
        at: page.cell(block, 1, 0),
        value: Value::text("5"),
    }]);
    number(&mut page, &at, "=TESTXMATCH(5, A1:A6)", 4.0);
    number(&mut page, &at, "=TESTXMATCH(\"5\", A1:A6)", 2.0);
    number(&mut page, &at, "=TESTXMATCH(\"APPLE\", A1:A6)", 1.0);
    // A key from a formula, and empty Text that is stored.
    number(&mut page, &at, "=TESTXMATCH(2+3, A1:A6)", 4.0);
    number(&mut page, &at, "=TESTXMATCH(\"\", A1:A6)", 5.0);
    let missing = error(&mut page, &at, "=TESTXMATCH(TRUE, A1:A6)", ErrorKind::NotAvailable);
    assert_eq!(missing.reason.as_ref().map(|r| r.code.as_ref()), Some("not_found"));
}

#[test]
fn duplicates_go_by_direction() {
    let mut page = Page::new();
    let (_, at) = sheet(&mut page);
    number(&mut page, &at, "=TESTXMATCH(\"banana\", A1:A6)", 3.0);
    number(&mut page, &at, "=TESTXMATCH(\"banana\", A1:A6, 0, -1)", 6.0);
    number(&mut page, &at, "=TESTXLOOKUP(\"banana\", A1:A6, B1:B6)", 30.0);
    number(&mut page, &at, "=TESTXLOOKUP(\"banana\", A1:A6, B1:B6, 0, -1)", 60.0);
}

#[test]
fn an_empty_key_finds_only_empty_positions() {
    let mut page = Page::new();
    let (block, at) = sheet(&mut page);
    // A1:A8 has nothing stored in A7 and A8; A5 holds empty Text.
    page.apply(vec![Operation::SetValue {
        at: page.cell(block, 1, 6),
        value: Value::Empty,
    }]);
    number(&mut page, &at, "=TESTXMATCH(G2, A1:A8)", 7.0);
    number(&mut page, &at, "=TESTXMATCH(G2, A1:A8, 0, -1)", 8.0);
    error(&mut page, &at, "=TESTXMATCH(G2, A1:A6)", ErrorKind::NotAvailable);
    // A blank in the middle of a sparse column, both ways.
    page.apply(vec![Operation::SetValue {
        at: page.cell(block, 9, 0),
        value: Value::number(1.0),
    }]);
    number(&mut page, &at, "=TESTXMATCH(G2, A1:A10)", 7.0);
    number(&mut page, &at, "=TESTXMATCH(G2, A1:A10, 0, -1)", 9.0);
    // In a stored List, an Empty item.
    let list = List::from_slots([Slot::new(Value::number(0.0)), Slot::new(Value::text("")), Slot::empty()]).unwrap();
    page.apply(vec![Operation::SetValue {
        at: page.cell(block, 0, 6),
        value: list.into(),
    }]);
    number(&mut page, &at, "=TESTXMATCH(G2, G1)", 3.0);
}

#[test]
fn errors_and_containers_in_the_line_never_match() {
    let mut page = Page::new();
    let (block, at) = sheet(&mut page);
    page.apply(vec![Operation::SetFormula {
        at: page.cell(block, 0, 0),
        text: "=1/0".into(),
    }]);
    number(&mut page, &at, "=TESTXMATCH(\"banana\", A1:A6)", 3.0);
    number(&mut page, &at, "=TESTXMATCH(3, {#N/A;3})", 2.0);
    // A stored List holding a List and then 3.
    let nested = List::from_slots([
        Slot::new(List::from_slots([Slot::new(Value::number(3.0))]).unwrap().into()),
        Slot::new(Value::number(3.0)),
    ])
    .unwrap();
    page.apply(vec![Operation::SetValue {
        at: page.cell(block, 0, 6),
        value: nested.into(),
    }]);
    number(&mut page, &at, "=TESTXMATCH(3, G1)", 2.0);
    // An error key comes back as itself.
    error(&mut page, &at, "=TESTXMATCH(1/0, A1:A6)", ErrorKind::Div0);
}

#[test]
fn lists_arrays_rows_and_columns() {
    let mut page = Page::new();
    let (_, at) = sheet(&mut page);
    // A List, an Array row and an Array column.
    number(&mut page, &at, "=TESTXMATCH(\"b\", [\"a\", \"b\", \"c\"])", 2.0);
    number(&mut page, &at, "=TESTXMATCH(3, {1,2,3})", 3.0);
    number(&mut page, &at, "=TESTXLOOKUP(2, {1,2,3}, {10,20,30})", 20.0);
    // A one-row range of the Grid.
    number(&mut page, &at, "=TESTXMATCH(20, A2:B2)", 2.0);
    // A 2-by-2 lookup range isn't a line.
    let refused = error(&mut page, &at, "=TESTXMATCH(1, {1,2;3,4})", ErrorKind::Value);
    assert_eq!(refused.reason.as_ref().map(|r| r.code.as_ref()), Some("expected_line"));
    // One value is one position.
    number(&mut page, &at, "=TESTXMATCH(7, 7)", 1.0);
    // VLOOKUP's shape: the first column searched, another one read.
    number(&mut page, &at, "=TESTVLOOKUP(\"banana\", A1:B6, 2)", 30.0);
    number(&mut page, &at, "=TESTVLOOKUP(5, {1,\"one\";5,\"five\"}, 1)", 5.0);
    error(&mut page, &at, "=TESTVLOOKUP(5, A1:B6, 3)", ErrorKind::Ref);
}

#[test]
fn the_matching_result_keeps_its_kind_and_never_spills() {
    let mut page = Page::new();
    let (block, at) = sheet(&mut page);
    // A row of results is an Array of one row.
    let row = evaluate(&mut page, &at, "=TESTXLOOKUP(\"banana\", A1:A6, A1:B6)");
    let Value::Array(array) = &row else { panic!("{row:?}") };
    assert_eq!((array.rows(), array.columns()), (1, 2));
    assert!(matches!(array.get(0, 1).and_then(Slot::value), Some(Value::Literal(Literal::Number(n))) if *n == 30.0));
    // A column of a List stays a List; a nested value comes back whole.
    let list = |items: &[&str]| -> Value {
        List::from_slots(items.iter().map(|item| Slot::new(Value::text(item))))
            .unwrap()
            .into()
    };
    let nested = List::from_slots([Slot::new(list(&["x"])), Slot::new(list(&["y", "z"]))]).unwrap();
    page.apply(vec![Operation::SetValue {
        at: page.cell(block, 0, 6),
        value: nested.into(),
    }]);
    let item = evaluate(&mut page, &at, "=TESTXLOOKUP(2, [1, 2], G1)");
    assert!(matches!(&item, Value::List(list) if list.len() == 2), "{item:?}");
    // An error result keeps its metadata.
    page.apply(vec![Operation::SetFormula {
        at: page.cell(block, 2, 1),
        text: "=TESTFAIL(\"why\")".into(),
    }]);
    let failed = error(
        &mut page,
        &at,
        "=TESTXLOOKUP(\"banana\", A1:A6, B1:B6)",
        ErrorKind::NotAvailable,
    );
    assert_eq!(failed.origin, Some(page.cell(block, 2, 1)));
    // In a cell, an Array result is held whole and spills nothing.
    let held = page.cell(block, 0, 7);
    page.apply(vec![Operation::SetFormula {
        at: held.clone(),
        text: "=TESTXLOOKUP(\"banana\", A1:A6, A1:B6)".into(),
    }]);
    assert!(matches!(evaluate(&mut page, &at, "=H1"), Value::Array(_)));
    assert!(evaluate(&mut page, &at, "=I1").is_empty());
}

#[test]
fn table_fields_are_read_in_place() {
    let mut page = Page::new();
    let (_, at) = sheet(&mut page);
    let mut value = Table::new(&["Name", "Price"]).unwrap();
    for (name, price) in [("pen", 2.0), ("ink", 5.0), ("pad", 3.0)] {
        super::PushRow::push_row(
            &mut value,
            vec![Slot::new(Value::text(name)), Slot::new(Value::number(price))],
        )
        .unwrap();
    }
    let new = BlockId::made_by(0);
    let data = page.engine.document_mut().keys.intern("data");
    page.apply(vec![
        Operation::AddBlock,
        Operation::SetProperty {
            at: Address::block(new).then(Step::Key(data)),
            slot: Slot::new(value.into()),
        },
        Operation::RenameBlock {
            block: new,
            name: "Stock".into(),
        },
    ]);
    number(&mut page, &at, "=TESTXLOOKUP(\"INK\", Stock[Name], Stock[Price])", 5.0);
    number(&mut page, &at, "=TESTXMATCH(\"ink\", Stock[Name][1:2])", 2.0);
    number(&mut page, &at, "=TESTXMATCH(3, Stock[Price], 1)", 3.0);
}

#[test]
fn nearest_matches_keep_to_the_keys_kind() {
    let mut page = Page::new();
    let (_, at) = sheet(&mut page);
    let data = "{10;\"x\";30;20;TRUE}";
    number(&mut page, &at, &format!("=TESTXMATCH(25, {data}, -1)"), 4.0);
    number(&mut page, &at, &format!("=TESTXMATCH(25, {data}, 1)"), 3.0);
    number(&mut page, &at, &format!("=TESTXMATCH(30, {data}, 1)"), 3.0);
    error(
        &mut page,
        &at,
        &format!("=TESTXMATCH(5, {data}, -1)"),
        ErrorKind::NotAvailable,
    );
    // Ties go by direction.
    number(&mut page, &at, "=TESTXMATCH(25, {20;10;20}, -1)", 1.0);
    number(&mut page, &at, "=TESTXMATCH(25, {20;10;20}, -1, -1)", 3.0);
    // Text, without case.
    number(&mut page, &at, "=TESTXMATCH(\"c\", {\"a\";\"B\";\"d\"}, -1)", 2.0);
}

#[test]
fn wildcards() {
    let mut page = Page::new();
    let (_, at) = sheet(&mut page);
    number(&mut page, &at, "=TESTXMATCH(\"BAN*\", A1:A6, 2)", 3.0);
    number(&mut page, &at, "=TESTXMATCH(\"?pple\", A1:A6, 2)", 1.0);
    number(&mut page, &at, "=TESTXMATCH(\"a~*\", {\"ab\";\"a*\"}, 2)", 2.0);
    // Without wildcard mode the star is a star.
    error(&mut page, &at, "=TESTXMATCH(\"BAN*\", A1:A6)", ErrorKind::NotAvailable);
    let refused = error(&mut page, &at, "=TESTXMATCH(\"BAN*\", A1:A6, 2, 2)", ErrorKind::Value);
    assert_eq!(
        refused.reason.as_ref().map(|r| r.code.as_ref()),
        Some("wildcard_sorted")
    );
}

#[test]
fn sorted_searches() {
    let mut page = Page::new();
    let (_, at) = sheet(&mut page);
    let up = "{1;3;3;3;7;9}";
    number(&mut page, &at, &format!("=TESTXMATCH(3, {up}, 0, 2)"), 2.0);
    number(&mut page, &at, &format!("=TESTXMATCH(5, {up}, -1, 2)"), 2.0);
    number(&mut page, &at, &format!("=TESTXMATCH(4, {up}, 1, 2)"), 5.0);
    error(
        &mut page,
        &at,
        &format!("=TESTXMATCH(10, {up}, 1, 2)"),
        ErrorKind::NotAvailable,
    );
    let down = "{9;7;3;3;1}";
    number(&mut page, &at, &format!("=TESTXMATCH(3, {down}, 0, -2)"), 3.0);
    number(&mut page, &at, &format!("=TESTXMATCH(5, {down}, -1, -2)"), 3.0);
    number(&mut page, &at, &format!("=TESTXMATCH(5, {down}, 1, -2)"), 2.0);
    // Typed: Text "3" never finds the Number 3 it would sort beside.
    error(
        &mut page,
        &at,
        "=TESTXMATCH(\"3\", {1;3}, 0, 2)",
        ErrorKind::NotAvailable,
    );
    error(
        &mut page,
        &at,
        "=TESTXMATCH(\"3\", {1;3}, -1, 2)",
        ErrorKind::NotAvailable,
    );
    // VLOOKUP's sorted mode.
    number(&mut page, &at, "=TESTVLOOKUP(8, {1,\"a\";5,\"b\";9,\"c\"}, 1, 1)", 5.0);
}

/// A small deterministic random source (xorshift).
struct Random(u64);

impl Random {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}

/// Every order gives what a forward scan gives, on data sorted its way: in
/// a Grid column (read in place) and in an Array (a value), which agree.
#[test]
fn every_order_agrees_with_a_scan_on_sorted_data() {
    let mut random = Random(0x9E37_79B9_7F4A_7C15);
    for _ in 0..40 {
        let mut page = Page::new();
        let length = 1 + random.below(12) as usize;
        let mut keys: Vec<u64> = (0..length).map(|_| random.below(8)).collect();
        keys.sort();
        let blanks = random.below(3) as usize;
        let cells: Vec<(u32, u32, String)> = keys
            .iter()
            .enumerate()
            .map(|(row, key)| (row as u32, 0, key.to_string()))
            .collect();
        let refs: Vec<(u32, u32, &str)> = cells.iter().map(|(r, c, t)| (*r, *c, t.as_str())).collect();
        let block = page.grid("Sheet", &refs);
        let at = page.cell(block, 0, 5);
        let range = format!("A1:A{}", length + blanks);
        let up = format!("{{{}}}", keys.iter().map(u64::to_string).collect::<Vec<_>>().join(";"));
        let down = format!(
            "{{{}}}",
            keys.iter().rev().map(u64::to_string).collect::<Vec<_>>().join(";")
        );
        for key in 0..9 {
            for how in [0, -1, 1] {
                let answer = |page: &mut Page, text: &str| match evaluate(page, &at, text) {
                    Value::Literal(Literal::Number(n)) => Some(n),
                    Value::Error(e) if e.kind == ErrorKind::NotAvailable => None,
                    other => panic!("{text}: {other:?}"),
                };
                let scan = answer(&mut page, &format!("=TESTXMATCH({key}, {range}, {how})"));
                let sorted = answer(&mut page, &format!("=TESTXMATCH({key}, {range}, {how}, 2)"));
                let array = answer(&mut page, &format!("=TESTXMATCH({key}, {up}, {how}, 2)"));
                assert_eq!(scan, sorted, "{key} {how} in {keys:?}");
                assert_eq!(scan, array, "{key} {how} in {keys:?}");
                // Descending: the same values, the other way round.
                let scan = answer(&mut page, &format!("=TESTXMATCH({key}, {down}, {how})"));
                let sorted = answer(&mut page, &format!("=TESTXMATCH({key}, {down}, {how}, -2)"));
                assert_eq!(scan, sorted, "{key} {how} in {keys:?} descending");
            }
        }
    }
}

/// A lookup in a cell follows edits, inserted rows, sorting and undo: its
/// result always matches a fresh calculation.
#[test]
fn lookups_in_cells_follow_edits_moves_sorts_and_undo() {
    let mut page = Page::new();
    let (block, at) = sheet(&mut page);
    let cell = page.cell(block, 0, 3);
    page.apply(vec![Operation::SetFormula {
        at: cell.clone(),
        text: "=TESTXLOOKUP(\"banana\", A1:A6, B1:B6)".into(),
    }]);
    number(&mut page, &at, "=D1", 30.0);
    let changes = page.apply(vec![Operation::SetValue {
        at: page.cell(block, 2, 0),
        value: Value::text("cherry"),
    }]);
    number(&mut page, &at, "=D1", 60.0);
    // Undo and redo.
    match page.send(Request::Undo(changes.record.clone())) {
        Reply::Undo(Ok(_)) => {}
        other => panic!("{other:?}"),
    }
    number(&mut page, &at, "=D1", 30.0);
    // A row inserted above the data: the range follows it.
    page.apply(vec![Operation::InsertLines {
        block,
        axis: Axis::Rows,
        at: 0,
        count: 1,
    }]);
    number(&mut page, &at, "=D2", 30.0);
    // A spill inside the searched range is read where it lands.
    page.apply(vec![Operation::SetFormula {
        at: page.cell(block, 7, 0),
        text: "=TESTSPILL([\"x\", \"banana\"])".into(),
    }]);
    page.apply(vec![Operation::SetFormula {
        at: page.cell(block, 1, 3),
        text: "=TESTXMATCH(\"banana\", A1:A10, 0, -1)".into(),
    }]);
    number(&mut page, &at, "=D2", 9.0);
}

#[test]
fn a_table_sort_moves_what_a_lookup_finds() {
    let mut page = Page::new();
    let (block, at) = sheet(&mut page);
    let mut value = Table::new(&["Name", "Price"]).unwrap();
    for (name, price) in [("pen", 2.0), ("ink", 5.0), ("pen", 3.0)] {
        super::PushRow::push_row(
            &mut value,
            vec![Slot::new(Value::text(name)), Slot::new(Value::number(price))],
        )
        .unwrap();
    }
    let new = BlockId::made_by(0);
    let data = page.engine.document_mut().keys.intern("data");
    let made = page.apply(vec![
        Operation::AddBlock,
        Operation::SetProperty {
            at: Address::block(new).then(Step::Key(data)),
            slot: Slot::new(value.into()),
        },
        Operation::RenameBlock {
            block: new,
            name: "Stock".into(),
        },
    ]);
    let Made::Block(stock) = made.made[0] else { panic!() };
    let cell = page.cell(block, 0, 3);
    page.apply(vec![Operation::SetFormula {
        at: cell,
        text: "=TESTXLOOKUP(\"pen\", Stock[Name], Stock[Price])".into(),
    }]);
    number(&mut page, &at, "=D1", 2.0);
    page.apply(vec![Operation::SortRows {
        table: Address::block(stock).then(Step::Key(data)),
        field: FieldId(1),
        descending: true,
    }]);
    number(&mut page, &at, "=D1", 3.0);
}

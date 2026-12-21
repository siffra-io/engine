//! R148: inspection observes stored references independently of calculation.

use super::wire::Page;
use crate::list::List;
use crate::*;

fn values(page: &mut Page, block: BlockId, rows: (u32, u32), columns: (u32, u32)) -> Vec<Drawn> {
    match page.ask(Asked::Window(WindowAsk {
        block,
        rows,
        columns,
        lanes: 0,
    })) {
        Ok(Answer::Window(window)) => window.values,
        other => panic!("window: {other:?}"),
    }
}

fn list_block(page: &mut Page) -> (BlockId, Address) {
    let list = List::from_slots((0..3).map(|n| Slot::new(Value::number(f64::from(n))))).unwrap();
    stored_block(page, "Months", list.into())
}

fn stored_block(page: &mut Page, name: &str, value: Value) -> (BlockId, Address) {
    let new = BlockId::made_by(0);
    let data = page.engine.document_mut().keys.intern("data");
    let made = page.apply(vec![
        Operation::AddBlock,
        Operation::RenameBlock {
            block: new,
            name: name.into(),
        },
        Operation::SetProperty {
            at: Address::block(new).then(Step::Key(data)),
            slot: Slot::new(value),
        },
    ]);
    let Made::Block(block) = made.made[0] else {
        panic!("no block")
    };
    (block, Address::block(block).then(Step::Key(data)))
}

#[test]
fn r148_a_range_requires_existing_positions_and_the_right_container() {
    let mut page = Page::new();
    let (_, data) = list_block(&mut page);
    let block = page.grid(
        "Sheet",
        &[(0, 0, "=TESTISREF(Months[1:2])"), (1, 0, "=TESTISREF(Months[9:10])")],
    );
    assert_eq!(
        values(&mut page, block, (0, 1), (0, 0)),
        vec![Drawn::Boolean(true), Drawn::Boolean(false)]
    );
    let changed = page.apply(vec![Operation::SetValue {
        at: data,
        value: Value::number(5.0),
    }]);
    assert_eq!(
        values(&mut page, block, (0, 1), (0, 0)),
        vec![Drawn::Boolean(false), Drawn::Boolean(false)]
    );
    page.send(Request::Undo(changed.record));
    assert_eq!(
        values(&mut page, block, (0, 1), (0, 0)),
        vec![Drawn::Boolean(true), Drawn::Boolean(false)]
    );
}

#[test]
fn r148_an_engine_error_does_not_hide_a_stored_formula() {
    let mut page = Page::new();
    let block = page.grid("Sheet", &[(0, 0, "=TESTNOCODE()")]);
    page.apply(vec![
        Operation::SetFormula {
            at: page.cell(block, 0, 1),
            text: "=TESTISREF(A1)".into(),
        },
        Operation::SetFormula {
            at: page.cell(block, 1, 1),
            text: "=TESTISFORMULA(A1)".into(),
        },
    ]);
    assert_eq!(
        values(&mut page, block, (0, 1), (1, 1)),
        vec![Drawn::Boolean(true), Drawn::Boolean(true)],
    );
}

#[test]
fn r148_a_volatile_inspector_settles_once_without_reading_itself() {
    let mut page = Page::new();
    let block = page.grid("Sheet", &[(0, 0, "=TESTIF(TESTNOW()=1,TESTISREF(A1),FALSE)")]);
    assert_eq!(values(&mut page, block, (0, 0), (0, 0)), vec![Drawn::Boolean(true)]);
    page.send(Request::RecalcVolatile);
    assert_eq!(values(&mut page, block, (0, 0), (0, 0)), vec![Drawn::Boolean(true)]);
}

#[test]
fn r148_an_explicit_spill_can_inspect_its_output_addresses() {
    let mut page = Page::new();
    let block = page.grid("Sheet", &[(0, 0, "=TESTSPILL(TESTIF(TESTISREF(B1),{1,2},{3,4}))")]);
    assert_eq!(
        values(&mut page, block, (0, 0), (0, 1)),
        vec![
            Drawn::Container(crate::wire::codes::kind::ARRAY, 1, 2),
            Drawn::Number(2.0)
        ]
    );
}

#[test]
fn r148_inspection_keeps_grid_and_list_positions_distinct() {
    let mut page = Page::new();
    let (block, data) = list_block(&mut page);
    page.apply(vec![Operation::SetFormula {
        at: data.then(Step::Item(0)),
        text: "=TESTIF(TESTISREF(Months[1]),A1,0)".into(),
    }]);
    assert_eq!(
        values(&mut page, block, (0, 0), (0, 0)),
        vec![Drawn::Error(ErrorKind::Ref)]
    );
}

#[test]
fn r148_consecutive_inspectors_follow_inserted_rows() {
    let mut page = Page::new();
    let block = page.grid("Sheet", &[(0, 0, "=TESTISREF(A1)"), (1, 0, "=TESTISREF(A2)")]);
    let changed = page.apply(vec![Operation::InsertLines {
        block,
        axis: Axis::Rows,
        at: 0,
        count: 1,
    }]);
    assert_eq!(
        values(&mut page, block, (1, 2), (0, 0)),
        vec![Drawn::Boolean(true), Drawn::Boolean(true)]
    );
    page.send(Request::Undo(changed.record));
    assert_eq!(
        values(&mut page, block, (0, 1), (0, 0)),
        vec![Drawn::Boolean(true), Drawn::Boolean(true)]
    );
}

#[test]
fn r148_inspection_cannot_turn_spill_feedback_into_a_value_read() {
    let mut page = Page::new();
    let block = page.grid(
        "Sheet",
        &[(0, 0, "=TESTSPILL(TESTIF(C1,{1,2},{3,4}))"), (0, 2, "=TESTISREF(B1)")],
    );
    let placed = vec![
        Drawn::Container(crate::wire::codes::kind::ARRAY, 1, 2),
        Drawn::Number(2.0),
    ];
    assert_eq!(values(&mut page, block, (0, 0), (0, 1)), placed);
    let changed = page.apply(vec![Operation::SetValue {
        at: page.cell(block, 0, 1),
        value: Value::number(10.0),
    }]);
    assert_eq!(
        values(&mut page, block, (0, 0), (0, 0)),
        vec![Drawn::Error(ErrorKind::Spill)]
    );
    page.send(Request::Undo(changed.record));
    assert_eq!(values(&mut page, block, (0, 0), (0, 1)), placed);

    page.apply(vec![Operation::SetFormula {
        at: page.cell(block, 0, 0),
        text: "=TESTSPILL(TESTIF(TESTISREF(A2),TESTSEQ(TESTSUM(A2)+2),{1;2}))".into(),
    }]);
    assert_eq!(
        values(&mut page, block, (0, 0), (0, 0)),
        vec![Drawn::Error(ErrorKind::Cycle)]
    );
}

#[test]
fn r148_array_and_table_ranges_validate_their_shape() {
    use super::PushRow;

    let mut page = Page::new();
    stored_block(&mut page, "Prices", Array::new(2, 2).unwrap().into());
    let mut table = Table::new(&["Qty", "Price"]).unwrap();
    table
        .push_row(vec![Slot::new(Value::number(1.0)), Slot::new(Value::number(2.0))])
        .unwrap();
    let qty = table.fields()[0].id;
    let (_, data) = stored_block(&mut page, "Orders", table.into());
    let block = page.grid(
        "Sheet",
        &[
            (0, 0, "=TESTISREF(Prices[1:2][1:2])"),
            (1, 0, "=TESTISREF(Prices[1:3][1:2])"),
            (2, 0, "=TESTISREF(Orders[Qty])"),
            (3, 0, "=TESTISREF(Orders[Qty][1:2])"),
        ],
    );
    let expected = vec![
        Drawn::Boolean(true),
        Drawn::Boolean(false),
        Drawn::Boolean(true),
        Drawn::Boolean(false),
    ];
    assert_eq!(values(&mut page, block, (0, 3), (0, 0)), expected);
    let changed = page.apply(vec![Operation::DeleteFields {
        table: data,
        fields: vec![qty],
    }]);
    assert_eq!(
        values(&mut page, block, (2, 3), (0, 0)),
        vec![Drawn::Boolean(false), Drawn::Boolean(false)]
    );
    page.send(Request::Undo(changed.record));
    assert_eq!(values(&mut page, block, (0, 3), (0, 0)), expected);
}

#[test]
fn r148_a_range_containing_a_nested_formula_keeps_its_value_cycle() {
    let mut page = Page::new();
    page.grid("Sheet", &[]);
    let (_, data) = list_block(&mut page);
    let array = Array::from_rows(vec![vec![super::wire::formula_text(
        "=TESTIF(TESTISREF(Sheet!A1),TESTSUM(Months[1:1]),0)",
    )]])
    .unwrap();
    let first = data.then(Step::Item(0));
    page.apply(vec![Operation::SetValue {
        at: first.clone(),
        value: array.into(),
    }]);
    let at = first.then(Step::Element(0, 0));
    let Ok(Answer::CellInfo(info)) = page.ask(Asked::CellInfo(at)) else {
        panic!("cell info")
    };
    assert_eq!(info.error.map(|error| error.kind), Some(ErrorKind::Cycle));
}

//! R108 ("new #k") and R109 (line styles and sizes as operations).

use super::PushRow;
use super::fingerprint::fingerprint;
use super::recalc::Sheet;
use crate::document::DATA;
use crate::names::Owner;
use crate::*;

fn apply(s: &mut Sheet, operations: Vec<Operation>) -> Result<Applied, EngineError> {
    s.doc.apply(Transaction::new(operations), &s.functions)
}

fn look(n: f64) -> Operation {
    let mut fill = Object::new();
    fill.set("n", Slot::new(Value::number(n))).unwrap();
    Operation::AddStyle {
        look: LookParts {
            fill: Some(fill),
            ..LookParts::default()
        },
    }
}

fn data(s: &mut Sheet, block: BlockId) -> Address {
    let data = s.doc.keys.intern(DATA);
    Address::block(block).then(Step::Key(data))
}

#[test]
fn r108_add_a_block_and_fill_it_is_one_transaction_and_one_undo_step() {
    let mut s = Sheet::new();
    let start = fingerprint(&mut s.doc);
    let new = BlockId::made_by(0);
    let grid = data(&mut s, new);
    let cell = grid.clone().then(Step::Cell(0, 0));
    let styled = cell.clone();
    let applied = apply(
        &mut s,
        vec![
            Operation::AddBlock,
            Operation::SetProperty {
                at: grid,
                slot: Slot::new(Grid::new().into()),
            },
            Operation::SetValue {
                at: cell,
                value: Value::number(5.0),
            },
            Operation::RenameBlock {
                block: new,
                name: "Extra".into(),
            },
            look(1.0),
            Operation::SetStyle {
                at: styled,
                style: Some(StyleId::made_by(4)),
            },
        ],
    )
    .unwrap();
    let [Made::Block(block), Made::Style(style)] = applied.made[..] else {
        panic!("{:?}", applied.made)
    };
    let at = data(&mut s, block).then(Step::Cell(0, 0));
    let slot = s.doc.peek(&at).unwrap();
    assert_eq!(format!("{:?}", slot.value()), format!("{:?}", Some(Value::number(5.0))));
    assert_eq!(slot.style, Some(style));
    assert_eq!(s.doc.namespace().owner("Extra"), Some(Owner::Block(block)));
    let after = fingerprint(&mut s.doc);
    s.doc.undo(&applied.record, &s.functions).unwrap();
    assert_eq!(fingerprint(&mut s.doc), start);
    s.doc.redo(&applied.record, &s.functions).unwrap();
    assert_eq!(fingerprint(&mut s.doc), after);
}

#[test]
fn r108_new_k_that_doesnt_point_at_an_add_of_its_kind_is_invalid_reference() {
    let mut s = Sheet::new();
    let start = fingerprint(&mut s.doc);
    let cases = [
        // Operation 0 adds a sheet, not a block.
        vec![
            Operation::AddSheet { name: "One".into() },
            Operation::RemoveBlock {
                block: BlockId::made_by(0),
            },
        ],
        // Operation 1 is this one.
        vec![
            Operation::AddBlock,
            Operation::RemoveBlock {
                block: BlockId::made_by(1),
            },
        ],
        // Operation 5 comes later.
        vec![
            Operation::RenameName {
                name: NameId::made_by(5),
                to: "x".into(),
            },
            Operation::AddName {
                name: "Rates".into(),
                content: Named::Value(Slot::new(Value::number(1.0))),
            },
        ],
        // Operation 0 adds nothing.
        vec![
            Operation::SetValue {
                at: s.at("A1"),
                value: Value::number(1.0),
            },
            Operation::SetStyle {
                at: s.at("A1"),
                style: Some(StyleId::made_by(0)),
            },
        ],
    ];
    for operations in cases {
        let error = apply(&mut s, operations).unwrap_err();
        assert_eq!(error, EngineError::InvalidReference);
        assert_eq!(fingerprint(&mut s.doc), start);
    }
}

#[test]
fn r108_new_k_reaches_ids_inside_the_values_an_operation_carries() {
    let mut s = Sheet::new();
    let mut inner = Object::new();
    inner
        .set("x", Slot::new(Value::number(1.0)).with_style(StyleId::made_by(0)))
        .unwrap();
    let key = s.doc.keys.intern("info");
    let at = Address::block(s.sheet).then(Step::Key(key));
    let applied = apply(
        &mut s,
        vec![
            look(2.0),
            Operation::SetProperty {
                at: at.clone(),
                slot: Slot::new(Value::from(inner)),
            },
        ],
    )
    .unwrap();
    let [Made::Style(style)] = applied.made[..] else {
        panic!()
    };
    let Some(Value::Object(object)) = s.doc.peek(&at).unwrap().value().cloned() else {
        panic!()
    };
    assert_eq!(object.get("x").unwrap().style, Some(style));
}

#[test]
fn r108_an_add_that_finds_its_look_already_there_counts() {
    let mut s = Sheet::new();
    let first = apply(&mut s, vec![look(3.0)]).unwrap().made;
    let a1 = s.at("A1");
    let applied = apply(
        &mut s,
        vec![
            look(3.0),
            Operation::SetStyle {
                at: a1.clone(),
                style: Some(StyleId::made_by(0)),
            },
        ],
    )
    .unwrap();
    assert_eq!(applied.made, first);
    let [Made::Style(style)] = first[..] else { panic!() };
    assert_eq!(s.doc.peek(&a1).unwrap().style, Some(style));
}

#[test]
fn r109_grid_line_styles_and_sizes_are_in_the_record_and_the_changed_list() {
    let mut s = Sheet::new();
    let style = apply(&mut s, vec![look(1.0)]).unwrap().made;
    let [Made::Style(style)] = style[..] else { panic!() };
    let sheet = s.sheet;
    let grid = data(&mut s, sheet);
    let start = fingerprint(&mut s.doc);
    let applied = apply(
        &mut s,
        vec![
            Operation::SetLineStyle {
                at: grid.clone(),
                axis: Axis::Rows,
                line: 2,
                style: Some(style),
            },
            Operation::SetLineSize {
                at: grid.clone(),
                axis: Axis::Columns,
                line: 1,
                size: Some(6),
            },
        ],
    )
    .unwrap();
    let sheet = s.doc.grid(s.sheet).unwrap();
    assert_eq!(sheet.row_style(2), Some(style));
    assert_eq!(sheet.column_size(1), Some(6));
    let rects: Vec<_> = applied
        .changed
        .cells
        .iter()
        .map(|(_, rect)| (rect.rows, rect.columns))
        .collect();
    assert!(rects.contains(&((2, 2), (0, limits::GRID_COLUMNS - 1))));
    assert!(rects.contains(&((0, limits::GRID_ROWS - 1), (1, 1))));
    let after = fingerprint(&mut s.doc);
    s.doc.undo(&applied.record, &s.functions).unwrap();
    assert_eq!(fingerprint(&mut s.doc), start);
    s.doc.redo(&applied.record, &s.functions).unwrap();
    assert_eq!(fingerprint(&mut s.doc), after);
    // Changed since: the record no longer fits.
    apply(
        &mut s,
        vec![Operation::SetLineSize {
            at: grid,
            axis: Axis::Columns,
            line: 1,
            size: None,
        }],
    )
    .unwrap();
    assert_eq!(
        s.doc.undo(&applied.record, &s.functions).unwrap_err(),
        EngineError::RecordMismatch
    );
}

#[test]
fn r109_table_columns_are_fields_by_position_and_arrays_have_no_sizes() {
    let mut s = Sheet::new();
    let style = apply(&mut s, vec![look(1.0)]).unwrap().made;
    let [Made::Style(style)] = style[..] else { panic!() };
    let mut table = Table::new(&["Name", "Qty"]).unwrap();
    table
        .push_row(vec![Slot::new(Value::text("a")), Slot::new(Value::number(1.0))])
        .unwrap();
    let (orders, matrix) = (s.doc.keys.intern("orders"), s.doc.keys.intern("matrix"));
    let orders = Address::block(s.sheet).then(Step::Key(orders));
    let matrix = Address::block(s.sheet).then(Step::Key(matrix));
    apply(
        &mut s,
        vec![
            Operation::SetProperty {
                at: orders.clone(),
                slot: Slot::new(table.into()),
            },
            Operation::SetProperty {
                at: matrix.clone(),
                slot: Slot::new(Array::new(2, 2).unwrap().into()),
            },
        ],
    )
    .unwrap();
    let nothing = Address::block(s.sheet).then(Step::Key(s.doc.keys.intern("nothing")));
    let start = fingerprint(&mut s.doc);
    let line = |at: &Address, axis, line, size: bool| {
        if size {
            Operation::SetLineSize {
                at: at.clone(),
                axis,
                line,
                size: Some(9),
            }
        } else {
            Operation::SetLineStyle {
                at: at.clone(),
                axis,
                line,
                style: Some(style),
            }
        }
    };
    let applied = apply(
        &mut s,
        vec![
            line(&orders, Axis::Columns, 1, false),
            line(&orders, Axis::Columns, 0, true),
            line(&orders, Axis::Rows, 0, true),
            line(&matrix, Axis::Rows, 1, false),
        ],
    )
    .unwrap();
    let Some(Value::Table(table)) = s.doc.peek(&orders).unwrap().value().cloned() else {
        panic!()
    };
    let qty = table.fields()[1].id;
    let name = table.fields()[0].id;
    assert_eq!(table.field_style(qty), Some(style));
    assert_eq!(table.field_width(name), Some(9));
    assert_eq!(table.row_height(0), Some(9));
    let Some(Value::Array(array)) = s.doc.peek(&matrix).unwrap().value().cloned() else {
        panic!()
    };
    assert_eq!(array.row_style(1), Some(style));
    assert!(applied.changed.properties.contains(&orders));
    s.doc.undo(&applied.record, &s.functions).unwrap();
    assert_eq!(fingerprint(&mut s.doc), start);

    for (operation, error) in [
        (line(&matrix, Axis::Rows, 0, true), EngineError::InvalidReference),
        (line(&orders, Axis::Columns, 2, false), EngineError::OutOfRange),
        (line(&orders, Axis::Rows, 1, true), EngineError::OutOfRange),
        (line(&matrix, Axis::Columns, 2, false), EngineError::OutOfRange),
        (
            Operation::SetLineStyle {
                at: orders.clone(),
                axis: Axis::Rows,
                line: 0,
                style: Some(StyleId(99)),
            },
            EngineError::MissingStyle,
        ),
        (line(&nothing, Axis::Rows, 0, true), EngineError::MissingProperty),
    ] {
        assert_eq!(apply(&mut s, vec![operation]).unwrap_err(), error);
        assert_eq!(fingerprint(&mut s.doc), start);
    }
}

#[test]
fn r50_a_named_reference_to_a_block_not_there_yet_is_read_once_it_is_added() {
    let mut s = Sheet::new();
    let next = BlockId(s.sheet.0 + 1);
    let a1 = s.at("A1");
    let target = data(&mut s, next).then(Step::Cell(0, 0));
    apply(
        &mut s,
        vec![
            Operation::AddName {
                name: "Later".into(),
                content: Named::Reference(Reference::new(target.clone())),
            },
            Operation::SetFormula {
                at: a1.clone(),
                text: "=Later+1".into(),
            },
        ],
    )
    .unwrap();
    assert!(matches!(s.doc.result(&a1).unwrap().value, Value::Error(_)));
    let grid = data(&mut s, BlockId::made_by(0));
    let applied = apply(
        &mut s,
        vec![
            Operation::AddBlock,
            Operation::SetProperty {
                at: grid,
                slot: Slot::new(Grid::new().into()),
            },
        ],
    )
    .unwrap();
    assert_eq!(applied.made, vec![Made::Block(next)]);
    assert_eq!(
        format!("{:?}", s.doc.result(&a1).unwrap().value),
        format!("{:?}", Value::number(1.0))
    );
}

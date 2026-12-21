//! R140: inserting, deleting, renaming and moving a Table's fields.
//! Every case goes through the byte API.

use super::PushRow;
use super::fingerprint::fingerprint;
use super::wire::Page;
use crate::table::FieldId;
use crate::*;

const ITEM: FieldId = FieldId(0);
const QTY: FieldId = FieldId(1);
const PRICE: FieldId = FieldId(2);

/// Orders (Item, Qty, Price: Pen 3 2.5, Pad 5 4), and Summary with
/// A1 `=TESTSUM(Orders[Qty])` and A2 `=Orders[Price][1]*2`.
struct Example {
    page: Page,
    orders: BlockId,
    table: Address,
    a1: Address,
    a2: Address,
}

fn example() -> Example {
    let mut page = Page::new();
    let mut table = Table::new(&["Item", "Qty", "Price"]).unwrap();
    for (item, qty, price) in [("Pen", 3.0, 2.5), ("Pad", 5.0, 4.0)] {
        table
            .push_row(vec![
                Slot::new(Value::text(item)),
                Slot::new(Value::number(qty)),
                Slot::new(Value::number(price)),
            ])
            .unwrap();
    }
    let new = BlockId::made_by(0);
    let data = page.engine.document_mut().keys.intern("data");
    let changes = page.apply(vec![
        Operation::AddBlock,
        Operation::SetProperty {
            at: Address::block(new).then(Step::Key(data)),
            slot: Slot::new(table.into()),
        },
        Operation::RenameBlock {
            block: new,
            name: "Orders".into(),
        },
    ]);
    let Made::Block(orders) = changes.made[0] else { panic!() };
    let summary = page.grid(
        "Summary",
        &[(0, 0, "=TESTSUM(Orders[Qty])"), (1, 0, "=Orders[Price][1]*2")],
    );
    let (a1, a2) = (page.cell(summary, 0, 0), page.cell(summary, 1, 0));
    Example {
        page,
        orders,
        table: Address::block(orders).then(Step::Key(data)),
        a1,
        a2,
    }
}

impl Example {
    fn apply(&mut self, operation: Operation) -> Changes {
        self.page.apply(vec![operation])
    }

    fn refused(&mut self, operation: Operation) -> EngineError {
        match self.page.send(Request::Apply(Transaction::new(vec![operation]))) {
            Reply::Apply(Err(error)) => error,
            other => panic!("expected a refusal, got {other:?}"),
        }
    }

    fn text(&mut self, at: &Address) -> String {
        match self.page.ask(Asked::CellInfo(at.clone())) {
            Ok(Answer::CellInfo(info)) => info.formula.expect("a formula"),
            other => panic!("cell info: {other:?}"),
        }
    }

    fn result(&self, at: &Address) -> Value {
        self.page.engine.document().result(at).expect("a result").value
    }

    fn table(&self) -> Table {
        match self
            .page
            .engine
            .document()
            .peek(&self.table)
            .as_ref()
            .and_then(Slot::value)
        {
            Some(Value::Table(table)) => (**table).clone(),
            other => panic!("{other:?}"),
        }
    }

    fn names(&self) -> Vec<String> {
        self.table()
            .fields()
            .iter()
            .map(|field| field.name.to_string())
            .collect()
    }

    /// Undoes `changes`, checks the document is as `before`, redoes it and
    /// checks it is as `after`.
    fn undo_and_redo(&mut self, changes: &Changes, before: &str, after: &str) {
        assert!(matches!(
            self.page.send(Request::Undo(changes.record.clone())),
            Reply::Undo(Ok(_))
        ));
        assert_eq!(fingerprint(self.page.engine.document_mut()), before);
        assert!(matches!(
            self.page.send(Request::Redo(changes.record.clone())),
            Reply::Redo(Ok(_))
        ));
        assert_eq!(fingerprint(self.page.engine.document_mut()), after);
    }
}

fn number(n: f64) -> String {
    format!("{:?}", Value::number(n))
}

fn print(e: &mut Example) -> String {
    fingerprint(e.page.engine.document_mut())
}

#[test]
fn r140_insert_field_adds_an_empty_field_with_the_next_id() {
    let mut e = example();
    let before = print(&mut e);
    let table = e.table.clone();
    let changes = e.apply(Operation::InsertField {
        table,
        at: 2,
        name: "Discount".into(),
    });
    assert!(matches!(changes.made[..], [Made::Field(FieldId(3))]));
    assert_eq!(e.names(), ["Item", "Qty", "Discount", "Price"]);
    let t = e.table();
    assert!((0..2).all(|row| {
        t.get(row, FieldId(3))
            .is_some_and(|slot| matches!(slot.value(), Some(Value::Empty)))
    }));
    // Formulas read fields by id: nothing changes.
    assert_eq!(format!("{:?}", e.result(&e.a1)), number(8.0));
    assert_eq!(format!("{:?}", e.result(&e.a2)), number(5.0));
    assert_eq!(e.text(&e.a2.clone()), "=Orders[Price][1]*2");
    let after = print(&mut e);
    e.undo_and_redo(&changes, &before, &after);
    // Left of Item, and last.
    let table = e.table.clone();
    e.apply(Operation::InsertField {
        table: table.clone(),
        at: 0,
        name: "Id".into(),
    });
    e.apply(Operation::InsertField {
        table,
        at: 5,
        name: "Note".into(),
    });
    assert_eq!(e.names(), ["Id", "Item", "Qty", "Discount", "Price", "Note"]);
}

#[test]
fn r140_a_new_field_reads_and_takes_cells_through_its_id() {
    let mut e = example();
    let table = e.table.clone();
    let changes = e.apply(Operation::InsertField {
        table: table.clone(),
        at: 3,
        name: "Total".into(),
    });
    let [Made::Field(total)] = changes.made[..] else {
        panic!()
    };
    let at = table.clone().then(Step::Field(total, 0));
    e.page.apply(vec![Operation::SetFormula {
        at: at.clone(),
        text: "=Orders[Qty][1]*Orders[Price][1]".into(),
    }]);
    assert_eq!(format!("{:?}", e.result(&at)), number(7.5));
}

#[test]
fn r140_insert_field_refuses_a_taken_or_bad_name_and_a_position_past_the_end() {
    let mut e = example();
    let table = e.table.clone();
    let before = print(&mut e);
    let insert = |name: &str, at: usize| Operation::InsertField {
        table: table.clone(),
        at,
        name: name.into(),
    };
    assert_eq!(e.refused(insert("qty", 1)), EngineError::NameTaken);
    assert_eq!(e.refused(insert(" Qty2", 1)), EngineError::InvalidName);
    assert_eq!(e.refused(insert("", 1)), EngineError::InvalidName);
    assert_eq!(e.refused(insert("Discount", 4)), EngineError::OutOfRange);
    assert_eq!(print(&mut e), before);
}

#[test]
fn r140_delete_fields_breaks_their_readers_and_undo_brings_them_back() {
    let mut e = example();
    let before = print(&mut e);
    let table = e.table.clone();
    let changes = e.apply(Operation::DeleteFields {
        table,
        fields: vec![QTY],
    });
    assert_eq!(e.names(), ["Item", "Price"]);
    assert_eq!(e.text(&e.a1.clone()), "=TESTSUM(#REF!)");
    assert!(matches!(e.result(&e.a1), Value::Error(error) if error.kind == ErrorKind::Ref));
    assert_eq!(format!("{:?}", e.result(&e.a2)), number(5.0));
    let after = print(&mut e);
    e.undo_and_redo(&changes, &before, &after);
    assert!(matches!(
        e.page.send(Request::Undo(changes.record.clone())),
        Reply::Undo(Ok(_))
    ));
    assert_eq!(e.text(&e.a1.clone()), "=TESTSUM(Orders[Qty])");
    assert_eq!(format!("{:?}", e.result(&e.a1)), number(8.0));
}

#[test]
fn r140_a_new_field_with_a_deleted_name_does_not_revive_its_readers() {
    let mut e = example();
    let table = e.table.clone();
    e.apply(Operation::DeleteFields {
        table: table.clone(),
        fields: vec![QTY],
    });
    let changes = e.apply(Operation::InsertField {
        table,
        at: 1,
        name: "Qty".into(),
    });
    assert!(matches!(changes.made[..], [Made::Field(FieldId(3))]));
    assert_eq!(e.text(&e.a1.clone()), "=TESTSUM(#REF!)");
}

#[test]
fn r140_delete_fields_takes_cells_style_and_width_and_keeps_one_field() {
    let mut e = example();
    let table = e.table.clone();
    let style = match e
        .page
        .apply(vec![Operation::AddStyle {
            look: LookParts {
                fill: Some(fill()),
                ..LookParts::default()
            },
        }])
        .made[0]
    {
        Made::Style(id) => id,
        other => panic!("{other:?}"),
    };
    e.page.apply(vec![
        Operation::SetLineStyle {
            at: table.clone(),
            axis: crate::lines::Axis::Columns,
            line: 2,
            style: Some(style),
        },
        Operation::SetLineSize {
            at: table.clone(),
            axis: crate::lines::Axis::Columns,
            line: 2,
            size: Some(30),
        },
    ]);
    assert_eq!(e.table().field_style(PRICE), Some(style));
    let before = print(&mut e);
    let changes = e.apply(Operation::DeleteFields {
        table: table.clone(),
        fields: vec![PRICE, ITEM, PRICE],
    });
    let t = e.table();
    assert_eq!(e.names(), ["Qty"]);
    assert_eq!((t.field_style(PRICE), t.field_width(PRICE)), (None, None));
    let after = print(&mut e);
    e.undo_and_redo(&changes, &before, &after);
    // Every field, or a field the Table doesn't have, is refused.
    let before = print(&mut e);
    let delete = |fields: Vec<FieldId>| Operation::DeleteFields {
        table: table.clone(),
        fields,
    };
    assert_eq!(e.refused(delete(vec![QTY])), EngineError::InvalidShape);
    assert_eq!(e.refused(delete(vec![QTY, FieldId(9)])), EngineError::MissingField);
    assert_eq!(e.refused(delete(vec![ITEM])), EngineError::MissingField);
    assert_eq!(print(&mut e), before);
}

#[test]
fn r140_rename_field_changes_only_the_text_formulas_show() {
    let mut e = example();
    let before = print(&mut e);
    let table = e.table.clone();
    let changes = e.apply(Operation::RenameField {
        table: table.clone(),
        field: PRICE,
        name: "Unit price".into(),
    });
    assert_eq!(e.names(), ["Item", "Qty", "Unit price"]);
    assert_eq!(e.text(&e.a2.clone()), "=Orders[Unit price][1]*2");
    assert_eq!(format!("{:?}", e.result(&e.a2)), number(5.0));
    let after = print(&mut e);
    e.undo_and_redo(&changes, &before, &after);
    // Another spelling of its own name is fine; a taken one isn't (R25).
    let rename = |field: FieldId, name: &str| Operation::RenameField {
        table: table.clone(),
        field,
        name: name.into(),
    };
    e.apply(rename(QTY, "QTY"));
    assert_eq!(e.names(), ["Item", "QTY", "Unit price"]);
    let before = print(&mut e);
    assert_eq!(e.refused(rename(ITEM, "qty")), EngineError::NameTaken);
    assert_eq!(e.refused(rename(ITEM, "Item ")), EngineError::InvalidName);
    assert_eq!(e.refused(rename(FieldId(7), "Other")), EngineError::MissingField);
    assert_eq!(print(&mut e), before);
}

#[test]
fn r140_move_field_takes_its_cells_and_look_and_no_formula_changes() {
    let mut e = example();
    let table = e.table.clone();
    e.page.apply(vec![Operation::SetLineSize {
        at: table.clone(),
        axis: crate::lines::Axis::Columns,
        line: 2,
        size: Some(30),
    }]);
    let before = print(&mut e);
    let changes = e.apply(Operation::MoveField {
        table: table.clone(),
        field: PRICE,
        to: 0,
    });
    assert_eq!(e.names(), ["Price", "Item", "Qty"]);
    let t = e.table();
    assert_eq!(
        format!("{:?}", t.get(1, PRICE).and_then(Slot::value)),
        format!("Some({})", number(4.0))
    );
    assert_eq!(t.field_width(PRICE), Some(30));
    assert_eq!(e.text(&e.a2.clone()), "=Orders[Price][1]*2");
    assert_eq!(format!("{:?}", e.result(&e.a1)), number(8.0));
    assert_eq!(format!("{:?}", e.result(&e.a2)), number(5.0));
    let after = print(&mut e);
    e.undo_and_redo(&changes, &before, &after);
    let before = print(&mut e);
    let to = |field: FieldId, to: usize| Operation::MoveField {
        table: table.clone(),
        field,
        to,
    };
    assert_eq!(e.refused(to(PRICE, 3)), EngineError::OutOfRange);
    assert_eq!(e.refused(to(FieldId(9), 0)), EngineError::MissingField);
    assert_eq!(print(&mut e), before);
}

#[test]
fn r140_field_operations_on_something_that_is_not_a_table() {
    let mut e = example();
    let grid = e.page.grid("Plain", &[]);
    let data = e.page.cell(grid, 0, 0).path[0];
    let at = Address::block(grid).then(data);
    assert_eq!(
        e.refused(Operation::RenameField {
            table: at,
            field: ITEM,
            name: "X".into(),
        }),
        EngineError::InvalidReference
    );
    let _ = e.orders;
}

#[test]
fn r140_several_field_changes_are_one_undo_step() {
    let mut e = example();
    let before = print(&mut e);
    let table = e.table.clone();
    let changes = e.page.apply(vec![
        Operation::InsertField {
            table: table.clone(),
            at: 3,
            name: "A".into(),
        },
        Operation::InsertField {
            table: table.clone(),
            at: 4,
            name: "B".into(),
        },
        Operation::MoveField {
            table: table.clone(),
            field: ITEM,
            to: 4,
        },
        Operation::RenameField {
            table: table.clone(),
            field: FieldId(3),
            name: "First".into(),
        },
    ]);
    assert!(matches!(
        changes.made[..],
        [Made::Field(FieldId(3)), Made::Field(FieldId(4))]
    ));
    assert_eq!(e.names(), ["Qty", "Price", "First", "B", "Item"]);
    let after = print(&mut e);
    e.undo_and_redo(&changes, &before, &after);
}

fn fill() -> Object {
    let mut fill = Object::new();
    fill.set("color", Slot::new(Value::text("red"))).unwrap();
    fill
}

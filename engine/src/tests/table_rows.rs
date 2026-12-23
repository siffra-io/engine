//! R240: a Table's rows in the change record: the rows added or removed, a
//! change of order, or the filters, and never the rest of the Table. Every
//! case goes through the byte API.

use super::fingerprint::fingerprint;
use super::wire::{Page, formula_text};
use crate::filters::{FilterOp, RowFilter};
use crate::*;

const ITEM: FieldId = FieldId(0);
const QTY: FieldId = FieldId(1);
const DOUBLE: FieldId = FieldId(2);
const PARTS: FieldId = FieldId(3);

/// Orders (Item, Qty, Double, Parts) with five rows: Qty 5, 3, 1, 4, 2 and
/// Double `=[@Qty]*2`. Row 2 has a style, row 4 a height, Pen's cell a
/// validation, Ink's Parts a List, and a comment sits on Pad. Summary's A1
/// adds up Double and its A2 reads the first Item.
struct Example {
    page: Page,
    table: Address,
    summary: BlockId,
}

fn example() -> Example {
    let mut page = Page::new();
    let mut table = Table::new(&["Item", "Qty", "Double", "Parts"]).unwrap();
    for (row, (item, qty)) in [("Pen", 5.0), ("Pad", 3.0), ("Ink", 1.0), ("Cap", 4.0), ("Box", 2.0)]
        .into_iter()
        .enumerate()
    {
        let parts = if item == "Ink" {
            list(&[1.0, 2.0])
        } else {
            Slot::empty()
        };
        let cells = vec![
            Slot::new(Value::text(item)),
            Slot::new(Value::number(qty)),
            Slot::empty(),
            parts,
        ];
        table.insert_row(row, cells).unwrap();
    }
    let orders = page.grid("Orders", &[]);
    let table_at = Address::block(orders).then(Step::Key(page.data));
    page.apply(vec![Operation::SetProperty {
        at: table_at.clone(),
        slot: Slot::new(table.into()),
    }]);
    let summary = page.grid(
        "Summary",
        &[(0, 0, "=TESTSUM(Orders[Double])"), (1, 0, "=Orders[Item][1]")],
    );
    let mut e = Example {
        page,
        table: table_at,
        summary,
    };
    let mut look = Object::new();
    look.set("n", Slot::new(Value::number(1.0))).unwrap();
    let mut setup: Vec<Operation> = (0..5)
        .map(|row| Operation::SetFormula {
            at: e.cell(DOUBLE, row),
            text: "=[@Qty]*2".into(),
        })
        .collect();
    let first = setup.len();
    setup.extend([
        Operation::AddStyle {
            look: LookParts {
                fill: Some(look.clone()),
                ..LookParts::default()
            },
        },
        Operation::AddValidation { object: look },
        Operation::SetLineStyle {
            at: e.table.clone(),
            axis: Axis::Rows,
            line: 1,
            style: Some(StyleId::made_by(first)),
        },
        Operation::SetLineSize {
            at: e.table.clone(),
            axis: Axis::Rows,
            line: 3,
            size: Some(9),
        },
        Operation::SetValidation {
            at: e.cell(ITEM, 0),
            validation: Some(ValidationId::made_by(first + 1)),
        },
        Operation::AddComment {
            anchor: e.cell(ITEM, 1),
            message: message(),
        },
    ]);
    e.page.apply(setup);
    e
}

fn message() -> Object {
    let mut message = Object::new();
    for key in ["content", "person", "timestamp"] {
        message.set(key, Slot::new(Value::text("x"))).unwrap();
    }
    message
}

fn list(items: &[f64]) -> Slot {
    let items = items.iter().map(|&n| Slot::new(Value::number(n)));
    Slot::new(List::from_slots(items).unwrap().into())
}

fn row(item: &str, qty: f64) -> Vec<Slot> {
    vec![
        Slot::new(Value::text(item)),
        Slot::new(Value::number(qty)),
        Slot::empty(),
        Slot::empty(),
    ]
}

fn filter(field: FieldId, op: FilterOp, value: Value) -> RowFilter {
    RowFilter { field, op, value }
}

impl Example {
    fn cell(&self, field: FieldId, row: u32) -> Address {
        self.table.clone().then(Step::Field(field, row))
    }

    fn insert(&self, at: usize, rows: Vec<Vec<Slot>>) -> Operation {
        Operation::InsertRows {
            table: self.table.clone(),
            at,
            rows,
        }
    }

    fn delete(&self, at: usize, count: usize) -> Operation {
        Operation::DeleteRows {
            table: self.table.clone(),
            at,
            count,
        }
    }

    fn sort(&self, field: FieldId, descending: bool) -> Operation {
        Operation::SortRows {
            table: self.table.clone(),
            field,
            descending,
        }
    }

    fn reorder(&self, order: &[usize]) -> Operation {
        Operation::ReorderRows {
            table: self.table.clone(),
            order: order.to_vec(),
        }
    }

    fn filters(&self, filters: Vec<RowFilter>) -> Operation {
        Operation::SetFilters {
            table: self.table.clone(),
            filters,
        }
    }

    fn set(&self, field: FieldId, row: u32, n: f64) -> Operation {
        Operation::SetValue {
            at: self.cell(field, row),
            value: Value::number(n),
        }
    }

    fn print(&mut self) -> String {
        fingerprint(self.page.engine.document_mut())
    }

    fn now(&self) -> Table {
        match self.page.engine.document().peek(&self.table).unwrap().value() {
            Some(Value::Table(table)) => (**table).clone(),
            other => panic!("{other:?}"),
        }
    }

    fn items(&self) -> String {
        let table = self.now();
        let texts = (0..table.row_count()).map(|row| match table.get(row, ITEM).unwrap().value() {
            Some(Value::Literal(Literal::Text(text))) => text.to_string(),
            other => format!("{other:?}"),
        });
        texts.collect::<Vec<_>>().join(" ")
    }

    fn sum(&self) -> f64 {
        let at = self.page.cell(self.summary, 0, 0);
        match self.page.engine.document().result(&at).unwrap().value {
            Value::Literal(Literal::Number(n)) => n,
            other => panic!("{other:?}"),
        }
    }

    fn undo(&mut self, record: &[u8]) -> Result<(), EngineError> {
        match self.page.send(Request::Undo(record.to_vec())) {
            Reply::Undo(answer) => answer.map(|_| ()),
            other => panic!("{other:?}"),
        }
    }

    fn redo(&mut self, record: &[u8]) -> Result<(), EngineError> {
        match self.page.send(Request::Redo(record.to_vec())) {
            Reply::Redo(answer) => answer.map(|_| ()),
            other => panic!("{other:?}"),
        }
    }

    /// Applies the operations, undoes, redoes and undoes them again: every
    /// time the document is exactly as it was on that side.
    fn there_and_back(&mut self, operations: Vec<Operation>) -> Vec<u8> {
        let before = self.print();
        let depth = self.now().depth();
        let record = self.page.apply(operations).record;
        let (after, depth_after) = (self.print(), self.now().depth());
        assert_ne!(before, after, "the operations change something");
        for _ in 0..2 {
            self.undo(&record).unwrap();
            assert_eq!(self.print(), before);
            assert_eq!(self.now().depth(), depth);
            self.redo(&record).unwrap();
            assert_eq!(self.print(), after);
            assert_eq!(self.now().depth(), depth_after);
        }
        self.undo(&record).unwrap();
        assert_eq!(self.print(), before);
        record
    }

    /// The record doesn't fit on this side, and trying changes nothing.
    fn misfits(&mut self, record: &[u8], undo: bool) {
        let before = self.print();
        let answer = if undo { self.undo(record) } else { self.redo(record) };
        assert_eq!(answer, Err(EngineError::RecordMismatch));
        assert_eq!(self.print(), before);
    }
}

#[test]
fn r240_rows_inserted_anywhere_go_and_come_back() {
    let mut e = example();
    for at in [0, 2, 5] {
        let one = e.insert(at, vec![row("New", 7.0)]);
        e.there_and_back(vec![one]);
        let mut nested = row("Deep", 1.0);
        nested[3] = list(&[1.0]);
        nested[2] = formula_text("=Orders[@Qty]*3");
        nested[0].style = Some(StyleId(1));
        nested[1].validation = Some(ValidationId(1));
        let many = e.insert(at, vec![row("New", 7.0), nested, row("Newer", 8.0)]);
        e.there_and_back(vec![many]);
    }
}

#[test]
fn r240_deleted_rows_come_back_with_cells_style_and_height() {
    let mut e = example();
    for (at, count) in [(0, 1), (2, 1), (4, 1), (1, 3), (0, 5)] {
        let delete = e.delete(at, count);
        e.there_and_back(vec![delete]);
    }
    // The styled row and the high one, from the middle.
    let delete = e.delete(1, 3);
    let record = e.page.apply(vec![delete]).record;
    assert_eq!(e.items(), "Pen Box");
    assert_eq!(e.now().depth(), 1, "the List went with its row");
    e.undo(&record).unwrap();
    let table = e.now();
    assert_eq!(table.depth(), 2);
    assert_eq!(table.row_style(1), Some(StyleId(1)));
    assert_eq!(table.row_height(3), Some(9));
    assert!(table.get(2, DOUBLE).unwrap().compiled().is_some());
    assert!(matches!(table.get(2, PARTS).unwrap().value(), Some(Value::List(_))));
    assert_eq!(e.sum(), 30.0);
}

#[test]
fn r240_an_empty_table_takes_rows_and_gives_them_back() {
    let mut e = example();
    let all = e.delete(0, 5);
    let gone = e.page.apply(vec![all]).record;
    assert_eq!(e.now().row_count(), 0);
    let first = e.insert(0, vec![row("First", 1.0)]);
    e.there_and_back(vec![first]);
    e.undo(&gone).unwrap();
    assert_eq!(e.items(), "Pen Pad Ink Cap Box");
}

#[test]
fn r240_a_sort_and_a_new_order_go_back_to_the_order_before() {
    let mut e = example();
    // Double sorts by its results (R150).
    for operation in [
        e.sort(QTY, false),
        e.sort(DOUBLE, true),
        e.sort(ITEM, false),
        e.reorder(&[4, 3, 2, 1, 0]),
        e.reorder(&[1, 2, 3, 4, 0]),
        e.reorder(&[0, 1, 2, 4, 3]),
    ] {
        e.there_and_back(vec![operation]);
    }
}

#[test]
fn r240_filters_go_back_to_the_filters_before() {
    let mut e = example();
    let first = e.filters(vec![
        filter(QTY, FilterOp::More, Value::number(2.0)),
        filter(ITEM, FilterOp::Filled, Value::Empty),
    ]);
    e.there_and_back(vec![first.clone()]);
    e.page.apply(vec![first]);
    let other = e.filters(vec![filter(ITEM, FilterOp::Contains, Value::text("p"))]);
    let none = e.filters(Vec::new());
    e.there_and_back(vec![other]);
    e.there_and_back(vec![none]);
}

#[test]
fn r240_a_change_that_changes_nothing_records_nothing() {
    let mut e = example();
    let sorted = e.sort(QTY, false);
    e.page.apply(vec![sorted.clone()]);
    let empty = e.page.apply(Vec::new()).record;
    for operation in [
        sorted,
        e.reorder(&[0, 1, 2, 3, 4]),
        e.insert(2, Vec::new()),
        e.delete(2, 0),
        e.filters(Vec::new()),
    ] {
        assert_eq!(e.page.apply(vec![operation]).record, empty);
    }
}

#[test]
fn r240_rows_of_a_table_inside_an_object() {
    let mut e = example();
    let held = e.page.engine.document_mut().keys.intern("box");
    let lines = e.page.engine.document_mut().keys.intern("lines");
    let mut table = Table::new(&["Item", "Qty", "Double", "Parts"]).unwrap();
    for (at, qty) in [3.0, 5.0, 1.0, 4.0, 2.0].into_iter().enumerate() {
        table.insert_row(at, row("Line", qty)).unwrap();
    }
    let mut object = Object::new();
    object.set("lines", Slot::new(table.into())).unwrap();
    let holder = Address::block(e.summary).then(Step::Key(held));
    e.page.apply(vec![Operation::SetProperty {
        at: holder.clone(),
        slot: Slot::new(object.into()),
    }]);
    e.table = holder.then(Step::Key(lines));
    for operation in [
        e.insert(1, vec![row("New", 7.0)]),
        e.delete(1, 2),
        e.sort(QTY, true),
        e.reorder(&[4, 0, 1, 2, 3]),
        e.filters(vec![filter(QTY, FilterOp::Less, Value::number(3.0))]),
    ] {
        e.there_and_back(vec![operation]);
    }
}

#[test]
fn r240_several_row_operations_in_one_transaction() {
    let mut e = example();
    let mixed = vec![
        e.insert(5, vec![row("New", 9.0), row("Newer", 0.0)]),
        e.set(QTY, 5, 6.0),
        Operation::SetFormula {
            at: e.cell(DOUBLE, 5),
            text: "=[@Qty]*2".into(),
        },
        e.sort(QTY, false),
        e.delete(0, 2),
        e.set(QTY, 0, 40.0),
        e.filters(vec![filter(QTY, FilterOp::More, Value::number(3.0))]),
        e.reorder(&[4, 3, 2, 1, 0]),
        e.insert(0, vec![row("Top", 1.0)]),
    ];
    e.there_and_back(mixed);
}

#[test]
fn r240_a_refused_transaction_puts_the_rows_back() {
    let mut e = example();
    let before = e.print();
    let last = e.delete(9, 1);
    for operation in [
        e.insert(2, vec![row("New", 7.0)]),
        e.delete(1, 3),
        e.sort(QTY, true),
        e.reorder(&[4, 3, 2, 1, 0]),
        e.filters(vec![filter(QTY, FilterOp::Is, Value::number(3.0))]),
        // One good row and one of the wrong length: neither goes in.
        e.insert(0, vec![row("Good", 1.0), vec![Slot::empty()]]),
    ] {
        let operations = vec![operation, last.clone()];
        let Reply::Apply(Err(_)) = e.page.send(Request::Apply(Transaction::new(operations))) else {
            panic!("refused")
        };
        assert_eq!(e.print(), before);
        assert_eq!(e.now().depth(), 2);
    }
}

/// One record of each kind, made on the same document and undone, so each
/// fits forwards; and applied again, so each fits backwards.
fn each_kind(e: &mut Example) -> Vec<Vec<u8>> {
    [
        e.insert(2, vec![row("New", 7.0)]),
        e.delete(2, 1),
        e.sort(QTY, true),
        e.reorder(&[4, 3, 2, 1, 0]),
        e.filters(vec![filter(QTY, FilterOp::Is, Value::number(3.0))]),
    ]
    .into_iter()
    .map(|operation| {
        let record = e.page.apply(vec![operation]).record;
        e.undo(&record).unwrap();
        record
    })
    .collect()
}

#[test]
fn r240_no_record_fits_another_number_of_rows() {
    let mut e = example();
    let records = each_kind(&mut e);
    let more = e.insert(0, vec![row("More", 1.0)]);
    for record in &records {
        // Done, then another row joined.
        e.redo(record).unwrap();
        let added = e.page.apply(vec![more.clone()]).record;
        e.misfits(record, true);
        e.undo(&added).unwrap();
        e.undo(record).unwrap();
        // Not done, and another row joined.
        let added = e.page.apply(vec![more.clone()]).record;
        e.misfits(record, false);
        e.undo(&added).unwrap();
        e.redo(record).unwrap();
        e.undo(record).unwrap();
    }
}

#[test]
fn r240_no_record_fits_other_fields_or_no_table() {
    let mut e = example();
    let records = each_kind(&mut e);
    let changes = [
        Operation::InsertField {
            table: e.table.clone(),
            at: 4,
            name: "Note".into(),
        },
        Operation::MoveField {
            table: e.table.clone(),
            field: QTY,
            to: 0,
        },
        Operation::DeleteFields {
            table: e.table.clone(),
            fields: vec![PARTS],
        },
        Operation::SetProperty {
            at: e.table.clone(),
            slot: Slot::new(Grid::new().into()),
        },
        Operation::RemoveProperty { at: e.table.clone() },
    ];
    for record in &records {
        for change in &changes {
            let changed = e.page.apply(vec![change.clone()]).record;
            e.misfits(record, false);
            e.undo(&changed).unwrap();
            e.redo(record).unwrap();
            let changed = e.page.apply(vec![change.clone()]).record;
            e.misfits(record, true);
            e.undo(&changed).unwrap();
            e.undo(record).unwrap();
        }
    }
}

#[test]
fn r240_rows_that_changed_are_not_taken_away() {
    let mut e = example();
    let insert = e.insert(2, vec![row("New", 7.0)]);
    let inserted = e.page.apply(vec![insert]).record;
    let changes = [
        e.set(QTY, 2, 8.0),
        Operation::SetStyle {
            at: e.cell(QTY, 2),
            style: Some(StyleId(1)),
        },
        Operation::SetValidation {
            at: e.cell(QTY, 2),
            validation: Some(ValidationId(1)),
        },
        Operation::SetLineStyle {
            at: e.table.clone(),
            axis: Axis::Rows,
            line: 2,
            style: Some(StyleId(1)),
        },
        Operation::SetLineSize {
            at: e.table.clone(),
            axis: Axis::Rows,
            line: 2,
            size: Some(4),
        },
        e.reorder(&[0, 1, 3, 2, 4, 5]),
    ];
    for change in changes {
        let changed = e.page.apply(vec![change]).record;
        e.misfits(&inserted, true);
        e.undo(&changed).unwrap();
    }
    e.undo(&inserted).unwrap();
    // A redone delete takes away only the rows it took before.
    let delete = e.delete(2, 1);
    let deleted = e.page.apply(vec![delete]).record;
    e.undo(&deleted).unwrap();
    let set = e.set(QTY, 2, 8.0);
    e.page.apply(vec![set]);
    e.misfits(&deleted, false);
}

#[test]
fn r240_a_change_elsewhere_in_the_table_does_not_stop_a_record() {
    let mut e = example();
    let insert = e.insert(2, vec![row("New", 7.0)]);
    let inserted = e.page.apply(vec![insert]).record;
    let set = e.set(QTY, 0, 50.0);
    e.page.apply(vec![set]);
    e.undo(&inserted).unwrap();
    assert_eq!(e.items(), "Pen Pad Ink Cap Box");
    assert_eq!(e.sum(), 120.0);
    e.redo(&inserted).unwrap();
    assert_eq!(e.items(), "Pen Pad New Ink Cap Box");
}

#[test]
fn r240_an_order_goes_back_only_from_the_order_it_made() {
    let mut e = example();
    let sort = e.sort(QTY, false);
    let sorted = e.page.apply(vec![sort]).record;
    assert_eq!(e.items(), "Ink Box Pad Cap Pen");
    // Sorted already: undone again and again it would scramble the rows.
    e.misfits(&sorted, false);
    let other = e.reorder(&[1, 0, 2, 3, 4]);
    let moved = e.page.apply(vec![other]).record;
    e.misfits(&sorted, true);
    e.misfits(&sorted, false);
    e.undo(&moved).unwrap();
    let swapped = [
        e.set(QTY, 0, 2.0),
        Operation::SetLineSize {
            at: e.table.clone(),
            axis: Axis::Rows,
            line: 0,
            size: Some(5),
        },
        Operation::SetFormula {
            at: e.cell(DOUBLE, 0),
            text: "=[@Qty]*3".into(),
        },
    ];
    for change in swapped {
        let changed = e.page.apply(vec![change]).record;
        e.misfits(&sorted, true);
        e.undo(&changed).unwrap();
    }
    e.undo(&sorted).unwrap();
    assert_eq!(e.items(), "Pen Pad Ink Cap Box");
    e.misfits(&sorted, true);
}

#[test]
fn r240_filters_go_back_only_from_the_filters_it_set() {
    let mut e = example();
    let first = e.filters(vec![filter(QTY, FilterOp::Is, Value::number(3.0))]);
    let first = e.page.apply(vec![first]).record;
    let second = e.filters(vec![filter(QTY, FilterOp::Is, Value::number(4.0))]);
    let second = e.page.apply(vec![second]).record;
    e.misfits(&first, true);
    e.misfits(&first, false);
    e.undo(&second).unwrap();
    e.undo(&first).unwrap();
    e.misfits(&first, true);
}

#[test]
fn r240_a_record_that_stops_halfway_changes_nothing() {
    let mut e = example();
    // Undone last to first: the sort fits, the insert before it doesn't.
    let two = vec![e.insert(5, vec![row("New", 0.0)]), e.sort(QTY, false)];
    let record = e.page.apply(two).record;
    e.undo(&record).unwrap();
    let set = e.set(QTY, 0, 9.0);
    e.page.apply(vec![set]);
    // Redone first to last: the insert fits, the sort doesn't.
    e.misfits(&record, false);
}

#[test]
fn r240_the_changed_list_still_names_the_table() {
    let mut e = example();
    let table = e.table.clone();
    for operation in [
        e.insert(1, vec![row("New", 7.0)]),
        e.delete(1, 2),
        e.sort(QTY, true),
        e.reorder(&[4, 0, 1, 2, 3]),
        e.filters(vec![filter(QTY, FilterOp::Less, Value::number(3.0))]),
    ] {
        let changes = e.page.apply(vec![operation]);
        assert!(changes.changed.properties.contains(&table));
        let Reply::Undo(Ok(undone)) = e.page.send(Request::Undo(changes.record)) else {
            panic!("undone")
        };
        assert!(undone.properties.contains(&table));
    }
}

#[test]
fn r240_a_record_is_as_big_as_its_change_and_not_the_table() {
    let sizes = |rows: usize| {
        let mut page = Page::new();
        let mut table = Table::new(&["Item", "Qty", "Double", "Parts"]).unwrap();
        let cells = (0..rows).map(|n| TableRow::new(row("Row", n as f64))).collect();
        table.put_rows(0, cells).unwrap();
        let orders = page.grid("Orders", &[]);
        let at = Address::block(orders).then(Step::Key(page.data));
        page.apply(vec![Operation::SetProperty {
            at: at.clone(),
            slot: Slot::new(table.into()),
        }]);
        let mut e = Example {
            page,
            table: at,
            summary: orders,
        };
        [
            e.insert(rows, vec![row("New", 1.0)]),
            e.delete(rows / 2, 1),
            e.filters(vec![filter(QTY, FilterOp::Is, Value::number(3.0))]),
            e.sort(QTY, true),
        ]
        .map(|operation| {
            let record = e.page.apply(vec![operation]).record;
            e.undo(&record).unwrap();
            record.len()
        })
    };
    let (small, big) = (sizes(100), sizes(10_000));
    assert_eq!(small[..3], big[..3]);
    assert!(big[..3].iter().all(|&size| size < 1_000), "{big:?}");
    // A position is 4 bytes.
    assert_eq!(big[3] - small[3], 4 * 9_900);
}

/// The checksum a sealed record ends with (FNV-1a), so changed bytes get
/// past it to the reader.
fn sealed_again(mut bytes: Vec<u8>) -> Vec<u8> {
    let body = bytes.len() - 8;
    bytes.truncate(body);
    let sum = bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    bytes.extend(sum.to_le_bytes());
    bytes
}

#[test]
fn r240_a_record_with_changed_bytes_never_panics() {
    let mut e = example();
    let records = each_kind(&mut e);
    let (doc, functions) = (e.page.engine.document().clone(), super::recalc::functions());
    let mut refused = 0;
    for record in records {
        assert_eq!(sealed_again(record.clone()), record);
        for at in 1..record.len() - 8 {
            for bit in 0..8 {
                let mut bytes = record.clone();
                bytes[at] ^= 1 << bit;
                let mut now = doc.clone();
                let Ok(opened) = crate::wire::unseal::unseal(&sealed_again(bytes), &mut now) else {
                    refused += 1;
                    continue;
                };
                for forward in [true, false] {
                    let answer = if forward {
                        now.redo(&opened, &functions)
                    } else {
                        now.undo(&opened, &functions)
                    };
                    assert!(matches!(answer, Ok(_) | Err(EngineError::RecordMismatch)), "{answer:?}");
                    refused += u32::from(answer.is_err());
                }
            }
        }
    }
    assert!(refused > 0);
}

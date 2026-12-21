//! R155: a Table's filters. Every case goes through the byte
//! API, and the hidden rows are read from the outline, as the page reads
//! them.

use super::PushRow;
use super::fingerprint::fingerprint;
use super::wire::Page;
use crate::filters::{FilterOp, RowFilter};
use crate::table::FieldId;
use crate::wire::answer::Answer;
use crate::*;

const ITEM: FieldId = FieldId(0);
const QTY: FieldId = FieldId(1);
const DOUBLE: FieldId = FieldId(2);

/// Orders (Item, Qty, Double): Pen 3, Pad 5, Ink with no Qty, and an
/// empty Item with the text "3". Double is `=[@Qty]*2` on every row (6,
/// 10, 0 and #VALUE!). Summary's A1 is `=TESTSUM(Orders[Qty])`.
struct Example {
    page: Page,
    table: Address,
    orders: BlockId,
    sum: Address,
}

fn example() -> Example {
    let mut page = Page::new();
    let mut table = Table::new(&["Item", "Qty", "Double"]).unwrap();
    let rows = [
        (Value::text("Pen"), Value::number(3.0)),
        (Value::text("Pad"), Value::number(5.0)),
        (Value::text("Ink"), Value::Empty),
        (Value::Empty, Value::text("3")),
    ];
    for (item, qty) in rows {
        table
            .push_row(vec![Slot::new(item), Slot::new(qty), Slot::empty()])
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
    let table = Address::block(orders).then(Step::Key(data));
    page.apply(
        (0..4)
            .map(|row| Operation::SetFormula {
                at: table.clone().then(Step::Field(DOUBLE, row)),
                text: "=[@Qty]*2".into(),
            })
            .collect(),
    );
    let summary = page.grid("Summary", &[(0, 0, "=TESTSUM(Orders[Qty])")]);
    let sum = page.cell(summary, 0, 0);
    Example {
        page,
        table,
        orders,
        sum,
    }
}

fn filter(field: FieldId, op: FilterOp, value: Value) -> RowFilter {
    RowFilter { field, op, value }
}

impl Example {
    fn set(&mut self, filters: Vec<RowFilter>) -> Changes {
        self.page.apply(vec![Operation::SetFilters {
            table: self.table.clone(),
            filters,
        }])
    }

    fn refused(&mut self, filters: Vec<RowFilter>) -> EngineError {
        let operation = Operation::SetFilters {
            table: self.table.clone(),
            filters,
        };
        match self.page.send(Request::Apply(Transaction::new(vec![operation]))) {
            Reply::Apply(Err(error)) => error,
            other => panic!("expected a refusal, got {other:?}"),
        }
    }

    /// The Orders block's filters and hidden rows, from the outline.
    fn outline(&mut self) -> (Vec<RowFilter>, Vec<u32>) {
        let Ok(Answer::Outline(outline)) = self.page.ask(Asked::Outline) else {
            panic!("outline")
        };
        let block = outline
            .blocks
            .into_iter()
            .find(|block| block.id == self.orders)
            .expect("Orders");
        (block.filters, block.hidden)
    }

    fn hidden(&mut self) -> Vec<u32> {
        self.outline().1
    }

    /// The rows hidden with only this filter.
    fn hides(&mut self, filter: RowFilter) -> Vec<u32> {
        self.set(vec![filter]);
        self.hidden()
    }
}

#[test]
fn r155_is_and_is_not_compare_as_equals_does() {
    let mut e = example();
    assert_eq!(e.hidden(), Vec::<u32>::new());
    // The text "3" is another kind, and Ink's empty Qty is not 3.
    assert_eq!(e.hides(filter(QTY, FilterOp::Is, Value::number(3.0))), [1, 2, 3]);
    assert_eq!(e.hides(filter(QTY, FilterOp::IsNot, Value::number(3.0))), [0]);
    assert_eq!(e.hides(filter(QTY, FilterOp::Is, Value::text("3"))), [0, 1, 2]);
    // Text compares without case (R87).
    assert_eq!(e.hides(filter(ITEM, FilterOp::Is, Value::text("pen"))), [1, 2, 3]);
    // An empty cell is never 0 here.
    assert_eq!(e.hides(filter(QTY, FilterOp::Is, Value::number(0.0))), [0, 1, 2, 3]);
}

#[test]
fn r155_more_and_less_pass_only_the_same_kind() {
    let mut e = example();
    assert_eq!(e.hides(filter(QTY, FilterOp::More, Value::number(4.0))), [0, 2, 3]);
    assert_eq!(e.hides(filter(QTY, FilterOp::Less, Value::number(4.0))), [1, 2, 3]);
    assert_eq!(e.hides(filter(ITEM, FilterOp::Less, Value::text("pen"))), [0, 3]);
}

#[test]
fn r155_contains_reads_text_only_and_filled_and_empty_read_emptiness() {
    let mut e = example();
    assert_eq!(e.hides(filter(ITEM, FilterOp::Contains, Value::text("p"))), [2, 3]);
    assert_eq!(e.hides(filter(ITEM, FilterOp::Contains, Value::text("AD"))), [0, 2, 3]);
    // The number 3 is never read as text; the text "3" is.
    assert_eq!(e.hides(filter(QTY, FilterOp::Contains, Value::text("3"))), [0, 1, 2]);
    assert_eq!(e.hides(filter(QTY, FilterOp::Filled, Value::Empty)), [2]);
    assert_eq!(e.hides(filter(QTY, FilterOp::Empty, Value::Empty)), [0, 1, 3]);
}

#[test]
fn r155_a_formula_is_read_by_its_result_and_errors_pass_only_is_not() {
    let mut e = example();
    // Double is 6, 10, 0 and #VALUE!.
    assert_eq!(e.hides(filter(DOUBLE, FilterOp::More, Value::number(6.0))), [0, 2, 3]);
    assert_eq!(e.hides(filter(DOUBLE, FilterOp::Is, Value::number(0.0))), [0, 1, 3]);
    assert_eq!(e.hides(filter(DOUBLE, FilterOp::IsNot, Value::number(0.0))), [2]);
    assert_eq!(
        e.hides(filter(DOUBLE, FilterOp::Filled, Value::Empty)),
        Vec::<u32>::new()
    );
}

#[test]
fn r155_a_row_shows_when_it_passes_every_filter() {
    let mut e = example();
    e.set(vec![
        filter(ITEM, FilterOp::Contains, Value::text("p")),
        filter(QTY, FilterOp::Less, Value::number(4.0)),
    ]);
    assert_eq!(e.hidden(), [1, 2, 3]);
}

#[test]
fn r155_the_rows_shown_follow_the_values() {
    let mut e = example();
    e.set(vec![filter(QTY, FilterOp::More, Value::number(4.0))]);
    assert_eq!(e.hidden(), [0, 2, 3]);
    let at = e.table.clone().then(Step::Field(QTY, 0));
    e.page.apply(vec![Operation::SetValue {
        at,
        value: Value::number(9.0),
    }]);
    assert_eq!(e.hidden(), [2, 3]);
    // Double follows its Qty through recalculation.
    e.set(vec![filter(DOUBLE, FilterOp::More, Value::number(12.0))]);
    assert_eq!(e.hidden(), [1, 2, 3]);
}

#[test]
fn r155_hiding_rows_changes_nothing_a_formula_reads() {
    let mut e = example();
    let sum = |e: &Example| format!("{:?}", e.page.engine.document().result(&e.sum).unwrap().value);
    assert_eq!(sum(&e), format!("{:?}", Value::number(8.0)));
    let changes = e.set(vec![filter(QTY, FilterOp::Is, Value::number(3.0))]);
    assert_eq!(sum(&e), format!("{:?}", Value::number(8.0)));
    // The page reads the block again, so it sees the new hidden rows.
    assert!(changes.changed.blocks.contains(&e.orders));
}

#[test]
fn r155_set_filters_is_one_undo_step_and_replaces_the_list() {
    let mut e = example();
    let none = fingerprint(e.page.engine.document_mut());
    let first = e.set(vec![
        filter(QTY, FilterOp::Is, Value::number(3.0)),
        filter(ITEM, FilterOp::Filled, Value::Empty),
    ]);
    let one = fingerprint(e.page.engine.document_mut());
    let second = e.set(vec![filter(ITEM, FilterOp::Empty, Value::Empty)]);
    let (filters, hidden) = e.outline();
    assert_eq!(filters.len(), 1);
    assert_eq!(filters[0].op, FilterOp::Empty);
    assert_eq!(hidden, [0, 1, 2]);
    assert!(matches!(e.page.send(Request::Undo(second.record)), Reply::Undo(Ok(_))));
    assert_eq!(fingerprint(e.page.engine.document_mut()), one);
    assert_eq!(e.hidden(), [1, 2, 3]);
    assert!(matches!(
        e.page.send(Request::Undo(first.record.clone())),
        Reply::Undo(Ok(_))
    ));
    assert_eq!(fingerprint(e.page.engine.document_mut()), none);
    assert_eq!(e.hidden(), Vec::<u32>::new());
    assert!(matches!(e.page.send(Request::Redo(first.record)), Reply::Redo(Ok(_))));
    assert_eq!(fingerprint(e.page.engine.document_mut()), one);
}

#[test]
fn r155_a_filter_that_does_not_fit_is_refused_and_changes_nothing() {
    let mut e = example();
    e.set(vec![filter(QTY, FilterOp::Is, Value::number(3.0))]);
    let before = fingerprint(e.page.engine.document_mut());
    let refusals = [
        (
            filter(FieldId(9), FilterOp::Filled, Value::Empty),
            EngineError::MissingField,
        ),
        (filter(QTY, FilterOp::Is, Value::Empty), EngineError::InvalidShape),
        (
            filter(QTY, FilterOp::More, Value::error(ErrorKind::Value)),
            EngineError::InvalidShape,
        ),
        (
            filter(ITEM, FilterOp::Contains, Value::number(1.0)),
            EngineError::InvalidShape,
        ),
        (
            filter(ITEM, FilterOp::Filled, Value::text("x")),
            EngineError::InvalidShape,
        ),
    ];
    for (bad, error) in refusals {
        // A good filter next to it doesn't make it through either.
        let refused = e.refused(vec![filter(ITEM, FilterOp::Filled, Value::Empty), bad]);
        assert_eq!(refused, error);
        assert_eq!(fingerprint(e.page.engine.document_mut()), before);
    }
    let grid = e.page.grid("Plain", &[]);
    let data = e.page.cell(grid, 0, 0).path[0];
    let operation = Operation::SetFilters {
        table: Address::block(grid).then(data),
        filters: Vec::new(),
    };
    assert!(matches!(
        e.page.send(Request::Apply(Transaction::new(vec![operation]))),
        Reply::Apply(Err(EngineError::InvalidReference))
    ));
}

#[test]
fn r155_filters_stay_with_their_field() {
    let mut e = example();
    e.set(vec![
        filter(QTY, FilterOp::More, Value::number(4.0)),
        filter(ITEM, FilterOp::Filled, Value::Empty),
    ]);
    let table = e.table.clone();
    e.page.apply(vec![
        Operation::MoveField {
            table: table.clone(),
            field: QTY,
            to: 2,
        },
        Operation::RenameField {
            table: table.clone(),
            field: QTY,
            name: "Count".into(),
        },
    ]);
    assert_eq!(e.hidden(), [0, 2, 3]);
    e.page.apply(vec![Operation::DeleteFields {
        table,
        fields: vec![QTY],
    }]);
    let (filters, hidden) = e.outline();
    assert_eq!(filters.len(), 1);
    assert_eq!(filters[0].field, ITEM);
    assert_eq!(hidden, [3]);
}

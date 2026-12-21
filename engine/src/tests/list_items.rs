//! `insert_items` and `delete_items`: a List's items in and out.
//! References to items stay by position
//! (R44, and R55's note: "Table, List, Array and property references are
//! always absolute"): no formula is rewritten, and nothing is marked deleted:
//! a position reads whatever item is there now. Every case goes through the
//! byte API.

use super::fingerprint::fingerprint;
use super::wire::{Page, formula_text};
use crate::list::List;
use crate::*;

/// Months (Jan, Feb, Mar, Apr), and Sheet with A1 `=Months[3]` and
/// A2 `=TESTSUM(Months[2:3])` over the numbers 1 to 4 in Totals.
struct Example {
    page: Page,
    months: Address,
    totals: Address,
    a1: Address,
    a2: Address,
}

fn list_block(page: &mut Page, name: &str, items: Vec<Slot>) -> Address {
    let new = BlockId::made_by(0);
    let data = page.engine.document_mut().keys.intern("data");
    let changes = page.apply(vec![
        Operation::AddBlock,
        Operation::SetProperty {
            at: Address::block(new).then(Step::Key(data)),
            slot: Slot::new(List::from_slots(items).unwrap().into()),
        },
        Operation::RenameBlock {
            block: new,
            name: name.into(),
        },
    ]);
    let Made::Block(id) = changes.made[0] else { panic!() };
    Address::block(id).then(Step::Key(data))
}

fn texts(items: &[&str]) -> Vec<Slot> {
    items.iter().map(|text| Slot::new(Value::text(text))).collect()
}

fn numbers(items: &[f64]) -> Vec<Slot> {
    items.iter().map(|n| Slot::new(Value::number(*n))).collect()
}

fn example() -> Example {
    let mut page = Page::new();
    let months = list_block(&mut page, "Months", texts(&["Jan", "Feb", "Mar", "Apr"]));
    let totals = list_block(&mut page, "Totals", numbers(&[1.0, 2.0, 3.0, 4.0]));
    let sheet = page.grid("Sheet", &[(0, 0, "=Months[3]"), (1, 0, "=TESTSUM(Totals[2:3])")]);
    let (a1, a2) = (page.cell(sheet, 0, 0), page.cell(sheet, 1, 0));
    Example {
        page,
        months,
        totals,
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

    fn shown(&self, at: &Address) -> String {
        match self.page.engine.document().result(at) {
            Ok(computed) => format!("{:?}", computed.value),
            Err(error) => format!("{error:?}"),
        }
    }

    fn items(&self, at: &Address) -> Vec<String> {
        match self.page.engine.document().peek(at).as_ref().and_then(Slot::value) {
            Some(Value::List(list)) => list
                .iter()
                .map(|slot| format!("{:?}", slot.value().cloned().unwrap_or(Value::Empty)))
                .collect(),
            other => panic!("{other:?}"),
        }
    }

    fn print(&mut self) -> String {
        fingerprint(self.page.engine.document_mut())
    }

    /// Undoes `changes`, checks the document is as `before`, redoes it and
    /// checks it is as `after`.
    fn undo_and_redo(&mut self, changes: &Changes, before: &str, after: &str) {
        assert!(matches!(
            self.page.send(Request::Undo(changes.record.clone())),
            Reply::Undo(Ok(_))
        ));
        assert_eq!(self.print(), before);
        assert!(matches!(
            self.page.send(Request::Redo(changes.record.clone())),
            Reply::Redo(Ok(_))
        ));
        assert_eq!(self.print(), after);
    }
}

fn text(t: &str) -> String {
    format!("{:?}", Value::text(t))
}

fn number(n: f64) -> String {
    format!("{:?}", Value::number(n))
}

#[test]
fn r44_insert_items_puts_values_before_a_position_and_references_stay_by_position() {
    let mut e = example();
    assert_eq!(e.shown(&e.a1), text("Mar"));
    let before = e.print();
    // "New" before item 2: Jan, New, Feb, Mar, Apr.
    let changes = e.apply(Operation::InsertItems {
        list: e.months.clone(),
        at: 1,
        items: texts(&["New"]),
    });
    let names: Vec<String> = ["Jan", "New", "Feb", "Mar", "Apr"].map(text).to_vec();
    assert_eq!(e.items(&e.months), names);
    // R44: `Months[3]` isn't rewritten and reads what is 3rd now.
    let a1 = e.a1.clone();
    assert_eq!(e.text(&a1), "=Months[3]");
    assert_eq!(e.shown(&e.a1), text("Feb"));
    // One undo step.
    let after = e.print();
    e.undo_and_redo(&changes, &before, &after);
    assert_eq!(e.shown(&e.a1), text("Feb"));
}

#[test]
fn r44_insert_items_at_the_end_and_several_at_once() {
    let mut e = example();
    e.apply(Operation::InsertItems {
        list: e.months.clone(),
        at: 4,
        items: texts(&["May", "Jun"]),
    });
    e.apply(Operation::InsertItems {
        list: e.months.clone(),
        at: 0,
        items: vec![Slot::new(Value::Empty), Slot::new(Value::Empty)],
    });
    let all: Vec<String> = ["", "", "Jan", "Feb", "Mar", "Apr", "May", "Jun"]
        .map(|t| {
            if t.is_empty() {
                format!("{:?}", Value::Empty)
            } else {
                text(t)
            }
        })
        .to_vec();
    assert_eq!(e.items(&e.months), all);
    assert_eq!(e.shown(&e.a1), text("Jan"));
}

#[test]
fn r44_delete_items_moves_later_items_up_and_never_makes_ref() {
    let mut e = example();
    let before = e.print();
    // Delete Feb and Mar: Jan, Apr. `Months[3]` is now past the end.
    let changes = e.apply(Operation::DeleteItems {
        list: e.months.clone(),
        at: 1,
        count: 2,
    });
    assert_eq!(e.items(&e.months), vec![text("Jan"), text("Apr")]);
    let a1 = e.a1.clone();
    assert_eq!(e.text(&a1), "=Months[3]");
    // Position 3 is past the end of two items: `#REF!` as for any position
    // outside the value (R41), not a deleted reference. Any third item, not
    // only undo, makes it read again.
    assert!(e.shown(&e.a1).contains("kind: Ref"), "{}", e.shown(&e.a1));
    let after = e.print();
    e.undo_and_redo(&changes, &before, &after);
    let more = e.apply(Operation::InsertItems {
        list: e.months.clone(),
        at: 2,
        items: texts(&["May"]),
    });
    assert_eq!(e.shown(&e.a1), text("May"));
    e.page.send(Request::Undo(more.record));
    // Deleting only item 2 makes Mar the new item 2 and Apr item 3.
    e.page.send(Request::Undo(changes.record));
    e.apply(Operation::DeleteItems {
        list: e.months.clone(),
        at: 1,
        count: 1,
    });
    assert_eq!(e.shown(&e.a1), text("Apr"));
}

#[test]
fn r44_a_range_of_items_reads_the_same_positions_after_an_insert_or_delete() {
    let mut e = example();
    assert_eq!(e.shown(&e.a2), number(5.0));
    e.apply(Operation::InsertItems {
        list: e.totals.clone(),
        at: 1,
        items: numbers(&[10.0]),
    });
    // 1, 10, 2, 3, 4: items 2 and 3 are 10 and 2.
    let a2 = e.a2.clone();
    assert_eq!(e.text(&a2), "=TESTSUM(Totals[2:3])");
    assert_eq!(e.shown(&e.a2), number(12.0));
    e.apply(Operation::DeleteItems {
        list: e.totals.clone(),
        at: 0,
        count: 2,
    });
    // 2, 3, 4: items 2 and 3 are 3 and 4.
    assert_eq!(e.shown(&e.a2), number(7.0));
}

#[test]
fn r44_formulas_inside_the_list_read_by_position_too() {
    // Item 3 holds `=Series[1]*2`, reading item 1 through the block's name.
    let mut page = Page::new();
    let mut items = numbers(&[5.0, 6.0]);
    items.push(formula_text("=Series[1]*2"));
    let series = list_block(&mut page, "Series", items);
    let mut e = Example {
        a1: series.clone().then(Step::Item(2)),
        a2: series.clone().then(Step::Item(2)),
        months: series.clone(),
        totals: series,
        page,
    };
    assert_eq!(e.shown(&e.a1), number(10.0));
    e.apply(Operation::InsertItems {
        list: e.months.clone(),
        at: 0,
        items: numbers(&[7.0]),
    });
    // 7, 5, 6, =Series[1]*2: the formula moved to item 4 and reads 7.
    let moved = e.months.clone().then(Step::Item(3));
    assert_eq!(e.text(&moved), "=Series[1]*2");
    assert_eq!(e.shown(&moved), number(14.0));
}

#[test]
fn r44_item_operations_refuse_a_bad_position_or_a_value_that_isnt_a_list() {
    let mut e = example();
    let before = e.print();
    let months = e.months.clone();
    assert_eq!(
        e.refused(Operation::InsertItems {
            list: months.clone(),
            at: 5,
            items: texts(&["x"]),
        }),
        EngineError::OutOfRange
    );
    assert_eq!(
        e.refused(Operation::DeleteItems {
            list: months.clone(),
            at: 3,
            count: 2,
        }),
        EngineError::OutOfRange
    );
    let sheet = Address {
        root: e.a1.root,
        path: e.a1.path[..1].to_vec(),
    };
    assert_eq!(
        e.refused(Operation::DeleteItems {
            list: sheet,
            at: 0,
            count: 1,
        }),
        EngineError::InvalidReference
    );
    let nothing = Address {
        root: months.root,
        path: vec![Step::Key(e.page.engine.document_mut().keys.intern("nothing"))],
    };
    assert_eq!(
        e.refused(Operation::InsertItems {
            list: nothing,
            at: 0,
            items: texts(&["x"]),
        }),
        EngineError::MissingProperty
    );
    assert_eq!(e.print(), before);
    // Deleting every item leaves an empty List (R26).
    e.apply(Operation::DeleteItems {
        list: months.clone(),
        at: 0,
        count: 4,
    });
    assert!(e.items(&months).is_empty());
}

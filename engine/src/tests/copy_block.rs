//! R138: `copy_block` duplicates a block. Every case goes through
//! the byte API.

use super::fingerprint::fingerprint;
use super::wire::{Page, formula_text};
use crate::list::List;
use crate::names::Owner;
use crate::*;

pub(super) fn property(page: &mut Page, block: BlockId, name: &str) -> Address {
    let key = page.engine.document_mut().keys.intern(name);
    Address::block(block).then(Step::Key(key))
}

pub(super) fn layout(x: f64) -> Value {
    let mut object = Object::new();
    object.set("x", Slot::new(Value::number(x))).unwrap();
    object.set("y", Slot::new(Value::number(0.0))).unwrap();
    Value::from(object)
}

fn copy(block: BlockId, name: &str) -> Operation {
    Operation::CopyBlock {
        block,
        name: name.into(),
        layout: layout(32.0),
    }
}

/// Copies `block` as `name` and answers the copy's id.
fn copied(page: &mut Page, block: BlockId, name: &str) -> BlockId {
    match page.apply(vec![copy(block, name)]).made[..] {
        [Made::Block(id)] => id,
        ref other => panic!("made {other:?}"),
    }
}

pub(super) fn set_number(page: &mut Page, at: &Address, n: f64) -> Changes {
    page.apply(vec![Operation::SetValue {
        at: at.clone(),
        value: Value::number(n),
    }])
}

pub(super) fn set_formula(page: &mut Page, at: &Address, text: &str) -> Changes {
    page.apply(vec![Operation::SetFormula {
        at: at.clone(),
        text: text.into(),
    }])
}

pub(super) fn cell_text(page: &mut Page, block: BlockId, row: u32, column: u32) -> String {
    let at = page.cell(block, row, column);
    text(page, &at)
}

pub(super) fn set_cell(page: &mut Page, block: BlockId, row: u32, column: u32, n: f64) -> Changes {
    let at = page.cell(block, row, column);
    set_number(page, &at, n)
}

pub(super) fn set_cell_formula(page: &mut Page, block: BlockId, row: u32, column: u32, text: &str) -> Changes {
    let at = page.cell(block, row, column);
    set_formula(page, &at, text)
}

fn shown(slot: Option<&Slot>) -> String {
    format!("{:?}", slot.and_then(Slot::value))
}

fn result(page: &Page, at: &Address) -> Value {
    page.engine.document().result(at).expect("a result").value
}

pub(super) fn number(page: &Page, at: &Address) -> f64 {
    match result(page, at) {
        Value::Literal(Literal::Number(n)) => n,
        other => panic!("{at:?}: {other:?}"),
    }
}

pub(super) fn text(page: &mut Page, at: &Address) -> String {
    match page.ask(Asked::CellInfo(at.clone())) {
        Ok(Answer::CellInfo(info)) => info.formula.expect("a formula"),
        other => panic!("cell info: {other:?}"),
    }
}

pub(super) fn refused(page: &mut Page, operations: Vec<Operation>) -> EngineError {
    match page.send(Request::Apply(Transaction::new(operations))) {
        Reply::Apply(Err(error)) => error,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

/// Every result is what a recalculation from nothing gives.
pub(super) fn same_as_fresh(page: &mut Page) {
    let mut fresh = page.engine.document().clone();
    fresh.invalidate();
    fresh.recalc(&super::recalc::functions());
    assert_eq!(fingerprint(page.engine.document_mut()), fingerprint(&mut fresh));
}

/// January from the proposal: B3 = 5, `total = January!B3*2`, C1 =
/// `=this.total+B3`, and references out of the block: to another block's
/// cell, to a Name, and to its own total by name.
fn january(page: &mut Page) -> BlockId {
    page.grid("Summary", &[(0, 0, "100")]);
    page.apply(vec![Operation::AddName {
        name: "Rate".into(),
        content: Named::Value(Slot::new(Value::number(7.0))),
    }]);
    let january = page.grid(
        "January",
        &[
            (2, 1, "5"),
            (0, 3, "=January.total"),
            (0, 4, "=Summary!A1"),
            (0, 5, "=Rate"),
        ],
    );
    let total = property(page, january, "total");
    set_formula(page, &total, "=January!B3*2");
    set_cell_formula(page, january, 0, 2, "=this.total+B3");
    january
}

#[test]
fn r138_references_inside_the_copy_to_the_block_point_at_the_copy() {
    let mut page = Page::new();
    let january = january(&mut page);
    let february = copied(&mut page, january, "February");
    let total = property(&mut page, february, "total");
    // Inside: by name, `this` and plain cells all read the copy.
    assert_eq!(text(&mut page, &total), "=February!B3*2");
    assert_eq!(cell_text(&mut page, february, 0, 2), "=this.total+B3");
    assert_eq!(cell_text(&mut page, february, 0, 3), "=February.total");
    // Outside: another block and a Name stay.
    assert_eq!(cell_text(&mut page, february, 0, 4), "=Summary!A1");
    assert_eq!(cell_text(&mut page, february, 0, 5), "=Rate");
    assert_eq!(number(&page, &page.cell(february, 0, 2)), 15.0);
    // The copy's numbers are its own.
    set_cell(&mut page, february, 2, 1, 50.0);
    assert_eq!(number(&page, &total), 100.0);
    assert_eq!(number(&page, &page.cell(february, 0, 2)), 150.0);
    assert_eq!(number(&page, &page.cell(february, 0, 3)), 100.0);
    assert_eq!(number(&page, &page.cell(february, 0, 4)), 100.0);
    assert_eq!(number(&page, &page.cell(february, 0, 5)), 7.0);
    // The original is untouched and reads itself.
    let january_total = property(&mut page, january, "total");
    assert_eq!(text(&mut page, &january_total), "=January!B3*2");
    assert_eq!(number(&page, &january_total), 10.0);
    assert_eq!(number(&page, &page.cell(january, 0, 2)), 15.0);
    same_as_fresh(&mut page);
}

#[test]
fn r138_references_from_outside_keep_reading_the_original() {
    let mut page = Page::new();
    let january = january(&mut page);
    let report = page.grid("Report", &[(0, 0, "=January.total"), (0, 1, "=January!B3")]);
    page.apply(vec![Operation::AddName {
        name: "Goal".into(),
        content: Named::Value(formula_text("=January.total*3")),
    }]);
    let february = copied(&mut page, january, "February");
    set_cell(&mut page, february, 2, 1, 50.0);
    assert_eq!(number(&page, &page.cell(report, 0, 0)), 10.0);
    assert_eq!(number(&page, &page.cell(report, 0, 1)), 5.0);
    let Some(Owner::Name(goal)) = page.engine.document().namespace().owner("Goal") else {
        panic!("Goal")
    };
    assert_eq!(number(&page, &Address::name(goal)), 30.0);
    // And they still follow the original.
    set_cell(&mut page, january, 2, 1, 1.0);
    assert_eq!(number(&page, &page.cell(report, 0, 0)), 2.0);
    assert_eq!(number(&page, &Address::name(goal)), 6.0);
    same_as_fresh(&mut page);
}

#[test]
fn r138_formulas_inside_values_and_tables_point_at_the_copy() {
    let mut page = Page::new();
    let january = page.grid("January", &[(0, 0, "4")]);
    // A formula inside a List, a Table cell, and a nested Object.
    let months = property(&mut page, january, "months");
    let list = List::from_slots([formula_text("=January!A1"), Slot::new(Value::number(1.0))]).unwrap();
    let mut table = Table::new(&["Name", "Qty"]).unwrap();
    let field = table.fields()[1].id;
    table
        .insert_row(0, vec![Slot::new(Value::text("a")), formula_text("=January!A1*2")])
        .unwrap();
    let mut inner = Object::new();
    inner.set("deep", formula_text("=January!A1*3")).unwrap();
    let orders = property(&mut page, january, "orders");
    let nested = property(&mut page, january, "nested");
    page.apply(vec![
        Operation::SetValue {
            at: months.clone(),
            value: Value::from(list),
        },
        Operation::SetValue {
            at: orders.clone(),
            value: Value::from(table),
        },
        Operation::SetValue {
            at: nested.clone(),
            value: Value::from(inner),
        },
    ]);
    let february = copied(&mut page, january, "February");
    set_cell(&mut page, february, 0, 0, 10.0);
    let item = property(&mut page, february, "months").then(Step::Item(0));
    assert_eq!(text(&mut page, &item), "=February!A1");
    assert_eq!(number(&page, &item), 10.0);
    let cell = property(&mut page, february, "orders").then(Step::Field(field, 0));
    assert_eq!(text(&mut page, &cell), "=February!A1*2");
    assert_eq!(number(&page, &cell), 20.0);
    let deep_key = page.engine.document_mut().keys.intern("deep");
    let deep = property(&mut page, february, "nested").then(Step::Key(deep_key));
    assert_eq!(text(&mut page, &deep), "=February!A1*3");
    assert_eq!(number(&page, &deep), 30.0);
    // January's own still read January.
    assert_eq!(number(&page, &months.then(Step::Item(0))), 4.0);
    same_as_fresh(&mut page);
}

#[test]
fn r138_this_total_in_the_copy_reads_its_own_total() {
    let mut page = Page::new();
    let january = page.grid("January", &[]);
    let total = property(&mut page, january, "total");
    set_number(&mut page, &total, 3.0);
    set_cell_formula(&mut page, january, 0, 0, "=this.total*10");
    let february = copied(&mut page, january, "February");
    assert_eq!(number(&page, &page.cell(february, 0, 0)), 30.0);
    let total = property(&mut page, february, "total");
    set_number(&mut page, &total, 4.0);
    assert_eq!(number(&page, &page.cell(february, 0, 0)), 40.0);
    assert_eq!(number(&page, &page.cell(january, 0, 0)), 30.0);
    same_as_fresh(&mut page);
}

#[test]
fn r138_the_copy_is_calculated_and_its_readers_wake() {
    let mut page = Page::new();
    // A formula typed before the copy's name was taken.
    let report = page.grid("Report", &[(0, 0, "=February!A2"), (0, 1, "=TESTSUM(February!A1:A3)")]);
    let january = page.grid(
        "January",
        &[(0, 0, "=TESTSPILL(TESTSEQ(3))"), (5, 0, "=TESTSUM(A1:A3)")],
    );
    assert_eq!(number(&page, &page.cell(january, 1, 0)), 2.0);
    let february = copied(&mut page, january, "February");
    // Results and spills are calculated for the copy.
    assert_eq!(number(&page, &page.cell(february, 1, 0)), 2.0);
    assert_eq!(number(&page, &page.cell(february, 5, 0)), 6.0);
    assert_eq!(number(&page, &page.cell(report, 0, 0)), 2.0);
    assert_eq!(number(&page, &page.cell(report, 0, 1)), 6.0);
    // The copy's formulas are filed: a change in it wakes its readers.
    set_cell_formula(&mut page, february, 0, 0, "=TESTSPILL(TESTSEQ(2))");
    assert!(result(&page, &page.cell(february, 2, 0)).is_empty());
    assert_eq!(number(&page, &page.cell(february, 5, 0)), 3.0);
    assert_eq!(number(&page, &page.cell(report, 0, 1)), 3.0);
    assert_eq!(number(&page, &page.cell(january, 5, 0)), 6.0);
    same_as_fresh(&mut page);
}

#[test]
fn r138_records_are_copied_whole_and_comments_are_not() {
    let mut page = Page::new();
    let january = page.grid("January", &[(0, 0, "1")]);
    let mut fill = Object::new();
    fill.set("color", Slot::new(Value::text("red"))).unwrap();
    let mut rule = Object::new();
    rule.set("allow", Slot::new(Value::text("whole"))).unwrap();
    let a1 = page.cell(january, 0, 0);
    let data = property(&mut page, january, "data");
    let kind = property(&mut page, january, "_type");
    let made = page
        .apply(vec![
            Operation::AddStyle {
                look: LookParts {
                    fill: Some(fill),
                    ..LookParts::default()
                },
            },
            Operation::AddValidation { object: rule },
            Operation::SetStyle {
                at: a1.clone(),
                style: Some(StyleId::made_by(0)),
            },
            Operation::SetValidation {
                at: a1.clone(),
                validation: Some(ValidationId::made_by(1)),
            },
            Operation::SetLineSize {
                at: data.clone(),
                axis: Axis::Columns,
                line: 1,
                size: Some(160),
            },
            Operation::SetLineStyle {
                at: data.clone(),
                axis: Axis::Rows,
                line: 2,
                style: Some(StyleId::made_by(0)),
            },
            Operation::SetValue {
                at: kind,
                value: Value::text("chart"),
            },
            Operation::MoveBlock {
                block: january,
                layout: layout(0.0),
            },
            Operation::AddComment {
                anchor: a1.clone(),
                message: {
                    let mut message = Object::new();
                    for (key, value) in [("content", "check"), ("person", "Siffra"), ("timestamp", "2026-11-06")] {
                        message.set(key, Slot::new(Value::text(value))).unwrap();
                    }
                    message
                },
            },
        ])
        .made;
    let [Made::Style(style), Made::Validation(rule), Made::Comment(_)] = made[..] else {
        panic!("made {made:?}")
    };
    let february = copied(&mut page, january, "February");
    let doc = page.engine.document();
    let b1 = page.cell(february, 0, 0);
    let slot = doc.peek(&b1).unwrap();
    assert_eq!(slot.style, Some(style));
    assert_eq!(slot.validation, Some(rule));
    let grid = doc.grid(february).unwrap();
    assert_eq!(grid.column_size(1), Some(160));
    assert_eq!(grid.row_style(2), Some(style));
    let copy = doc.block(february).unwrap();
    assert_eq!(shown(copy.get("_type")), format!("{:?}", Some(&Value::text("chart"))));
    assert_eq!(
        shown(copy.get("_name")),
        format!("{:?}", Some(&Value::text("February")))
    );
    assert_eq!(shown(copy.get("_layout")), format!("{:?}", Some(&layout(32.0))));
    // Keys keep their order (R27).
    let keys = |id| {
        doc.block(id)
            .unwrap()
            .object()
            .keys()
            .map(String::from)
            .collect::<Vec<_>>()
    };
    assert_eq!(keys(february), keys(january));
    // The comment stays with January; the copy starts with none.
    let anchors: Vec<_> = doc.comments().map(|(_, comment)| comment.anchor.clone()).collect();
    assert_eq!(anchors.len(), 1);
    assert_eq!(anchors[0].target, a1);
}

#[test]
fn r138_errors_refuse_the_whole_transaction() {
    let mut page = Page::new();
    let january = page.grid("January", &[(0, 0, "1")]);
    page.apply(vec![Operation::AddName {
        name: "Rate".into(),
        content: Named::Value(Slot::new(Value::number(7.0))),
    }]);
    let start = fingerprint(page.engine.document_mut());
    assert_eq!(
        refused(&mut page, vec![copy(BlockId(99), "February")]),
        EngineError::MissingBlock
    );
    for name in ["january", "January", "jaNUary", "rate", "RATe"] {
        assert_eq!(
            refused(&mut page, vec![copy(january, name)]),
            EngineError::NameTaken,
            "{name}"
        );
    }
    for name in ["", " Feb", "TOTAL", "JANUARY", "A1", "this", "True", "12", "Feb!"] {
        assert_eq!(
            refused(&mut page, vec![copy(january, name)]),
            EngineError::InvalidBlockName,
            "{name:?}"
        );
    }
    // Two copies under one name, and a copy whose next operation fails.
    let twice = vec![copy(january, "February"), copy(january, "february")];
    assert_eq!(refused(&mut page, twice), EngineError::NameTaken);
    let then_fails = vec![copy(january, "February"), Operation::RemoveBlock { block: BlockId(99) }];
    assert_eq!(refused(&mut page, then_fails), EngineError::MissingBlock);
    assert_eq!(fingerprint(page.engine.document_mut()), start);
    // The id the refused copies would have had is free again (R100).
    let february = copied(&mut page, january, "February");
    assert_eq!(february, BlockId(january.0 + 1));
}

#[test]
fn r138_the_copy_is_one_transaction_and_one_undo_step() {
    let mut page = Page::new();
    let january = january(&mut page);
    let summary = BlockId(0);
    let start = fingerprint(page.engine.document_mut());
    // Copy, fill the copy as "new #k", and push a neighbour (R108).
    let new = BlockId::made_by(0);
    let changes = page.apply(vec![
        copy(january, "February"),
        Operation::SetValue {
            at: page.cell(new, 2, 1),
            value: Value::number(50.0),
        },
        Operation::MoveBlock {
            block: summary,
            layout: layout(64.0),
        },
    ]);
    let [Made::Block(february)] = changes.made[..] else {
        panic!("made {:?}", changes.made)
    };
    assert_eq!(number(&page, &page.cell(february, 0, 2)), 150.0);
    let after = fingerprint(page.engine.document_mut());
    assert!(matches!(
        page.send(Request::Undo(changes.record.clone())),
        Reply::Undo(Ok(_))
    ));
    assert_eq!(fingerprint(page.engine.document_mut()), start);
    assert!(page.engine.document().block(february).is_none());
    assert!(!page.engine.document().namespace().is_taken("February"));
    assert!(matches!(page.send(Request::Redo(changes.record)), Reply::Redo(Ok(_))));
    assert_eq!(fingerprint(page.engine.document_mut()), after);
    // The copy is live after redo.
    set_cell(&mut page, february, 2, 1, 1.0);
    assert_eq!(number(&page, &page.cell(february, 0, 2)), 3.0);
    same_as_fresh(&mut page);
}

#[test]
fn r138_a_copy_with_waiting_line_shifts_reads_as_the_original_does() {
    let mut page = Page::new();
    let january = page.grid(
        "January",
        &[(0, 0, "1"), (1, 0, "2"), (0, 1, "=TESTSUM(A1:A2)+January!A2")],
    );
    // A row inserted above row 2: the Grid's formulas have the shift waiting.
    page.apply(vec![Operation::InsertLines {
        block: january,
        axis: Axis::Rows,
        at: 1,
        count: 1,
    }]);
    assert_eq!(cell_text(&mut page, january, 0, 1), "=TESTSUM(A1:A3)+January!A3");
    let february = copied(&mut page, january, "February");
    assert_eq!(cell_text(&mut page, february, 0, 1), "=TESTSUM(A1:A3)+February!A3");
    assert_eq!(number(&page, &page.cell(february, 0, 1)), 5.0);
    // Each Grid shifts on its own from here: the blank row goes again.
    page.apply(vec![Operation::DeleteLines {
        block: february,
        axis: Axis::Rows,
        at: 1,
        count: 1,
    }]);
    assert_eq!(cell_text(&mut page, february, 0, 1), "=TESTSUM(A1:A2)+February!A2");
    assert_eq!(cell_text(&mut page, january, 0, 1), "=TESTSUM(A1:A3)+January!A3");
    assert_eq!(number(&page, &page.cell(february, 0, 1)), 5.0);
    same_as_fresh(&mut page);
}

#[test]
fn r138_formulas_waiting_for_the_copys_name_bind_to_it_and_undo() {
    let mut page = Page::new();
    // January, and the copy itself, read a February nothing holds yet.
    let january = page.grid("January", &[(0, 0, "3"), (0, 1, "=February!A1*2")]);
    let start = fingerprint(page.engine.document_mut());
    let changes = page.apply(vec![copy(january, "February")]);
    let [Made::Block(february)] = changes.made[..] else {
        panic!("made {:?}", changes.made)
    };
    let edit = set_cell(&mut page, february, 0, 0, 4.0);
    assert_eq!(number(&page, &page.cell(january, 0, 1)), 8.0);
    assert_eq!(number(&page, &page.cell(february, 0, 1)), 8.0);
    assert!(matches!(page.send(Request::Undo(edit.record)), Reply::Undo(Ok(_))));
    assert!(matches!(
        page.send(Request::Undo(changes.record.clone())),
        Reply::Undo(Ok(_))
    ));
    assert_eq!(fingerprint(page.engine.document_mut()), start);
    assert!(matches!(page.send(Request::Redo(changes.record)), Reply::Redo(Ok(_))));
    assert_eq!(cell_text(&mut page, february, 0, 1), "=February!A1*2");
    assert_eq!(number(&page, &page.cell(february, 0, 1)), 6.0);
    same_as_fresh(&mut page);
}

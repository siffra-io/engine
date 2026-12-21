//! R137: Properties people add, and `this`. Every case goes
//! through the byte API.

use super::wire::{Page, formula_text};
use crate::list::List;
use crate::*;

/// A block's property address.
fn property(page: &mut Page, block: BlockId, name: &str) -> Address {
    let key = page.engine.document_mut().keys.intern(name);
    Address::block(block).then(Step::Key(key))
}

fn set_number(page: &mut Page, at: &Address, n: f64) -> Changes {
    page.apply(vec![Operation::SetValue {
        at: at.clone(),
        value: Value::number(n),
    }])
}

fn set_formula(page: &mut Page, at: &Address, text: &str) -> Changes {
    page.apply(vec![Operation::SetFormula {
        at: at.clone(),
        text: text.into(),
    }])
}

/// What a slot holds now, after the engine's recalculation.
fn result(page: &Page, at: &Address) -> Value {
    page.engine.document().result(at).expect("a result").value
}

fn number(page: &Page, at: &Address) -> f64 {
    match result(page, at) {
        Value::Literal(Literal::Number(n)) => n,
        other => panic!("{at:?}: {other:?}"),
    }
}

fn error(page: &Page, at: &Address) -> ErrorKind {
    match result(page, at) {
        Value::Error(error) => error.kind,
        other => panic!("{at:?}: {other:?}"),
    }
}

/// The formula text the engine prints for a slot (cell info).
fn text(page: &mut Page, at: &Address) -> String {
    match page.ask(Asked::CellInfo(at.clone())) {
        Ok(Answer::CellInfo(info)) => info.formula.expect("a formula"),
        other => panic!("cell info: {other:?}"),
    }
}

fn refused(page: &mut Page, operations: Vec<Operation>) -> EngineError {
    match page.send(Request::Apply(Transaction::new(operations))) {
        Reply::Apply(Err(error)) => error,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[test]
fn r137_this_reads_the_block_that_holds_the_formula() {
    let mut page = Page::new();
    let january = page.grid("January", &[(0, 0, "4")]);
    let total = property(&mut page, january, "total");
    let target = property(&mut page, january, "target");
    set_number(&mut page, &total, 10.0);
    // A property and a cell of the same block both read `this.`.
    set_formula(&mut page, &target, "=this.total*2");
    let a2 = page.cell(january, 1, 0);
    set_formula(&mut page, &a2, "=this.target+this!A1");
    assert_eq!(number(&page, &target), 20.0);
    assert_eq!(number(&page, &a2), 24.0);
    // From outside, the block's name; the same values.
    let other = page.grid("Summary", &[]);
    let b1 = page.cell(other, 0, 1);
    set_formula(&mut page, &b1, "=January.target");
    assert_eq!(number(&page, &b1), 20.0);
    // Any spelling reads `this`; it is always written `this`.
    set_formula(&mut page, &target, "=THIS.total*This!A1");
    assert_eq!(number(&page, &target), 40.0);
    assert_eq!(text(&mut page, &target), "=this.total*this!A1");
    // A range and a position step into its data, as after a block's name.
    let a3 = page.cell(january, 2, 0);
    set_formula(&mut page, &a3, "=TESTSUM(this!A1:A2)");
    assert_eq!(number(&page, &a3), 48.0);
    assert_eq!(text(&mut page, &a3), "=TESTSUM(this!A1:A2)");
    // A key nothing holds yet is #REF!, as `January.missing` is.
    let a4 = page.cell(january, 3, 0);
    set_formula(&mut page, &a4, "=this.missing");
    assert_eq!(error(&page, &a4), ErrorKind::Ref);
}

#[test]
fn r137_readers_of_this_wake_when_the_property_changes() {
    let mut page = Page::new();
    let january = page.grid("January", &[]);
    let total = property(&mut page, january, "total");
    let a1 = page.cell(january, 0, 0);
    set_formula(&mut page, &a1, "=this.total+1");
    assert_eq!(error(&page, &a1), ErrorKind::Ref);
    // Added, changed, removed and added again.
    set_number(&mut page, &total, 5.0);
    assert_eq!(number(&page, &a1), 6.0);
    set_number(&mut page, &total, 7.0);
    assert_eq!(number(&page, &a1), 8.0);
    page.apply(vec![Operation::RemoveProperty { at: total.clone() }]);
    assert_eq!(error(&page, &a1), ErrorKind::Ref);
    set_number(&mut page, &total, 1.0);
    assert_eq!(number(&page, &a1), 2.0);
    // Formulas filled down a column read it too.
    for row in 1..4 {
        let at = page.cell(january, row, 0);
        set_formula(&mut page, &at, "=this.total*A1");
    }
    set_number(&mut page, &total, 3.0);
    for row in 1..4 {
        assert_eq!(number(&page, &page.cell(january, row, 0)), 12.0);
    }
}

#[test]
fn r137_a_copied_block_reads_the_copy() {
    let mut page = Page::new();
    let january = page.grid("January", &[]);
    let february = page.grid("February", &[]);
    for (block, n) in [(january, 1.0), (february, 2.0)] {
        let total = property(&mut page, block, "total");
        set_number(&mut page, &total, n);
    }
    let a1 = page.cell(january, 0, 0);
    set_formula(&mut page, &a1, "=this.total*10");
    // Copied cell by cell (paste).
    page.apply(vec![Operation::CopyCells {
        from: january,
        rows: (0, 0),
        columns: (0, 0),
        to: february,
        at: (0, 0),
    }]);
    let copied = page.cell(february, 0, 0);
    assert_eq!(number(&page, &copied), 20.0);
    // Copied as text, the way the app duplicates a block.
    let typed = text(&mut page, &a1);
    assert_eq!(typed, "=this.total*10");
    let b1 = page.cell(february, 0, 1);
    set_formula(&mut page, &b1, &typed);
    assert_eq!(number(&page, &b1), 20.0);
    assert_eq!(number(&page, &a1), 10.0);
}

#[test]
fn r137_renaming_the_block_keeps_this() {
    let mut page = Page::new();
    let january = page.grid("January", &[]);
    let total = property(&mut page, january, "total");
    set_number(&mut page, &total, 3.0);
    let a1 = page.cell(january, 0, 0);
    set_formula(&mut page, &a1, "=this.total");
    page.apply(vec![Operation::RenameBlock {
        block: january,
        name: "Jan".into(),
    }]);
    assert_eq!(text(&mut page, &a1), "=this.total");
    assert_eq!(number(&page, &a1), 3.0);
}

#[test]
fn r137_undo_and_redo() {
    let mut page = Page::new();
    let january = page.grid("January", &[]);
    let total = property(&mut page, january, "total");
    set_number(&mut page, &total, 4.0);
    let a1 = page.cell(january, 0, 0);
    let first = set_formula(&mut page, &a1, "=this.total");
    let second = set_formula(&mut page, &a1, "=this.total*2");
    assert_eq!(number(&page, &a1), 8.0);
    assert!(matches!(
        page.send(Request::Undo(second.record.clone())),
        Reply::Undo(Ok(_))
    ));
    assert_eq!(text(&mut page, &a1), "=this.total");
    assert_eq!(number(&page, &a1), 4.0);
    assert!(matches!(
        page.send(Request::Undo(first.record.clone())),
        Reply::Undo(Ok(_))
    ));
    assert!(result(&page, &a1).is_empty());
    assert!(matches!(page.send(Request::Redo(first.record)), Reply::Redo(Ok(_))));
    assert!(matches!(page.send(Request::Redo(second.record)), Reply::Redo(Ok(_))));
    assert_eq!(text(&mut page, &a1), "=this.total*2");
    set_number(&mut page, &total, 5.0);
    assert_eq!(number(&page, &a1), 10.0);
}

#[test]
fn r137_nothing_can_be_called_this() {
    let mut page = Page::new();
    let january = page.grid("January", &[]);
    for name in ["this", "This", "THIS", "tHiS"] {
        let error = refused(
            &mut page,
            vec![Operation::RenameBlock {
                block: january,
                name: name.into(),
            }],
        );
        assert_eq!(error, EngineError::InvalidBlockName, "{name}");
        let error = refused(
            &mut page,
            vec![Operation::AddName {
                name: name.into(),
                content: Named::Value(Slot::new(Value::number(1.0))),
            }],
        );
        assert_eq!(error, EngineError::InvalidBlockName, "{name}");
    }
    // A key may still be called `this`.
    let this = property(&mut page, january, "this");
    set_number(&mut page, &this, 9.0);
    let a1 = page.cell(january, 0, 0);
    set_formula(&mut page, &a1, "=January.this+this.this");
    assert_eq!(number(&page, &a1), 18.0);
}

#[test]
fn r137_this_in_a_name_is_refused() {
    let mut page = Page::new();
    page.grid("January", &[]);
    let error = refused(
        &mut page,
        vec![Operation::AddName {
            name: "Goal".into(),
            content: Named::Value(formula_text("=this.total")),
        }],
    );
    assert_eq!(error, EngineError::InvalidReference);
}

#[test]
fn r137_in_a_validation_this_is_the_checked_cells_block() {
    let mut page = Page::new();
    let january = page.grid("January", &[]);
    let february = page.grid("February", &[]);
    for (block, n) in [(january, 10.0), (february, 1.0)] {
        let limit = property(&mut page, block, "limit");
        set_number(&mut page, &limit, n);
    }
    let mut rule = Object::new();
    rule.set("allow", Slot::new(Value::text("custom"))).unwrap();
    rule.set("custom", formula_text("=this.limit>5")).unwrap();
    let changes = page.apply(vec![Operation::AddValidation { object: rule }]);
    let Made::Validation(id) = changes.made[0] else {
        panic!("made {:?}", changes.made);
    };
    for (block, passes) in [(january, true), (february, false)] {
        let at = page.cell(block, 0, 0);
        page.apply(vec![
            Operation::SetValue {
                at: at.clone(),
                value: Value::number(1.0),
            },
            Operation::SetValidation {
                at: at.clone(),
                validation: Some(id),
            },
        ]);
        let checked = page.engine.document().check(&at).unwrap().unwrap();
        assert_eq!(checked.passes, Some(passes), "{block:?}");
    }
}

#[test]
fn r137_the_outline_lists_each_blocks_properties_in_order() {
    let mut page = Page::new();
    let january = page.grid("January", &[(0, 0, "1")]);
    for name in ["total", "_note", "target", "months"] {
        let at = property(&mut page, january, name);
        set_number(&mut page, &at, 1.0);
    }
    // Another spelling writes the same key (R27).
    let again = property(&mut page, january, "TOTAL");
    set_number(&mut page, &again, 2.0);
    let Ok(Answer::Outline(outline)) = page.ask(Asked::Outline) else {
        panic!("outline");
    };
    let block = outline.blocks.iter().find(|b| b.id == january).unwrap();
    assert_eq!(block.properties, ["total", "target", "months"]);
    // A block with none lists none.
    page.grid("Empty", &[]);
    let Ok(Answer::Outline(outline)) = page.ask(Asked::Outline) else {
        panic!("outline");
    };
    assert!(
        outline
            .blocks
            .iter()
            .any(|b| b.name.as_deref() == Some("Empty") && b.properties.is_empty())
    );
}

#[test]
fn r137_a_property_or_a_name_holds_a_list() {
    let mut page = Page::new();
    let january = page.grid("January", &[]);
    let list = || {
        let items = [1.0, 2.0, 3.0].map(|n| Slot::new(Value::number(n)));
        Value::from(List::from_slots(items).unwrap())
    };
    let months = property(&mut page, january, "months");
    page.apply(vec![
        Operation::SetValue {
            at: months.clone(),
            value: list(),
        },
        Operation::AddName {
            name: "Weights".into(),
            content: Named::Value(Slot::new(list())),
        },
    ]);
    let a1 = page.cell(january, 0, 0);
    set_formula(&mut page, &a1, "=TESTSUM(this.months)+TESTSUM(Weights)+this.months[2]");
    assert_eq!(number(&page, &a1), 14.0);
}

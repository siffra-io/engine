//! R112: how many rows a reference to a whole field or a whole container says
//! it has. The answer reads the container where it is stored, so it must be
//! what its results would say.

use super::field_ranges::{Example, TOTAL, example};
use crate::error::Question;
use crate::wire::codes::resolve;
use crate::*;

/// What the text points at from Calc!A1: its status, kind, rows and columns.
fn points_at(sales: &mut Example, text: &str) -> (u8, u8, u32, u32) {
    let asked = Asked::Resolve {
        text: text.into(),
        at: sales.a1.clone(),
    };
    match sales.page.ask(asked) {
        Ok(Answer::Resolve(r)) => (r.status, r.points_at, r.rows, r.columns),
        other => panic!("{text}: {other:?}"),
    }
}

/// Sales with a formula in every row of Total.
fn with_formulas() -> Example {
    let mut sales = example();
    let formula = Operation::SetFieldFormula {
        table: sales.table.clone(),
        field: TOTAL,
        text: Some("=[@Jan]+[@Feb]+[@Mar]".into()),
    };
    sales.apply(formula);
    sales
}

/// Gives Sales a property.
fn property(sales: &mut Example, name: &str, slot: Slot) {
    let key = sales.page.engine.document_mut().keys.intern(name);
    let at = Address {
        root: sales.table.root,
        path: vec![Step::Key(key)],
    };
    sales.apply(Operation::SetProperty { at, slot });
}

#[test]
fn r112_a_whole_field_has_the_rows_of_its_table() {
    let mut sales = with_formulas();
    let field = |rows, columns| (resolve::OK, resolve::TABLE_FIELD, rows, columns);
    assert_eq!(points_at(&mut sales, "Sales[Jan]"), field(3, 1));
    assert_eq!(points_at(&mut sales, "Sales[Total]"), field(3, 1));
    assert_eq!(points_at(&mut sales, "Sales[Jan:Total]"), field(3, 4));
    let table = sales.table.clone();
    sales.apply(Operation::DeleteRows { table, at: 0, count: 3 });
    assert_eq!(points_at(&mut sales, "Sales[Jan]"), field(0, 1));
    assert_eq!(points_at(&mut sales, "Sales[Jan:Total]"), field(0, 4));
}

#[test]
fn r112_a_property_has_the_size_its_results_have() {
    let mut sales = with_formulas();
    let mut list = List::new();
    for slot in [Slot::new(Value::number(1.0)), Slot::empty(), Slot::empty()] {
        list.push(slot).unwrap();
    }
    property(&mut sales, "steps", Slot::new(list.into()));
    assert_eq!(
        points_at(&mut sales, "Sales.steps"),
        (resolve::OK, resolve::PROPERTY, 3, 1)
    );

    // A Grid reaches as far as what its cells show: the formula in C3 shows
    // nothing, so B1 is the last cell.
    let area = sales.page.grid("Area", &[(0, 1, "=1"), (2, 2, "=Calc!Z9")]);
    let c3 = sales.page.cell(area, 2, 2);
    let shown = sales.page.engine.document().result(&c3).unwrap().value;
    assert!(shown.is_empty(), "{shown:?}");
    assert_eq!(
        points_at(&mut sales, "Area.data"),
        (resolve::OK, resolve::PROPERTY, 1, 2)
    );
}

/// The one answer that isn't what it was: a formula in the Table that the
/// engine gave up on. The whole Table can't be read as a value then, and a
/// reference to any of its fields used to say `missing`, though the field and
/// its rows are there. It says where they are.
#[test]
fn r112_a_field_is_found_when_a_formula_in_its_table_has_no_answer() {
    let mut sales = with_formulas();
    let cell = sales.table.clone().then(Step::Field(TOTAL, 1));
    // Only spills that never settle end like this, so it is put in by hand.
    let gave_up = Err(EngineError::Unspecified(Question::SpillEdges));
    let document = sales.page.engine.document_mut();
    document.calc.results.insert(cell, gave_up);
    assert!(document.result(&sales.table).is_err());

    let field = |columns| (resolve::OK, resolve::TABLE_FIELD, 3, columns);
    assert_eq!(points_at(&mut sales, "Sales[Jan]"), field(1));
    assert_eq!(points_at(&mut sales, "Sales[Jan:Total]"), field(4));
    // As a list of fields already did.
    assert_eq!(points_at(&mut sales, "Sales[Jan,Mar]"), field(2));
}

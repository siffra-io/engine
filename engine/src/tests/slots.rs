//! R30–R33: slots.

use super::{PushRow, RemoveProperty};
use crate::*;

use super::document_with_ids;

fn record() -> Slot {
    Slot::new(Value::number(7.0))
        .with_style(StyleId(3))
        .with_validation(ValidationId(9))
}

fn is_record(slot: &Slot) -> bool {
    let seven = matches!(slot.value(), Some(Value::Literal(Literal::Number(n))) if *n == 7.0);
    seven && slot.style == Some(StyleId(3)) && slot.validation == Some(ValidationId(9))
}

#[test]
fn r30_every_place_that_holds_a_value_is_a_slot() {
    let mut doc = document_with_ids(3, 9);
    let id = doc.add_block();
    doc.set_property(id, "property", record()).unwrap();
    assert!(is_record(doc.block(id).unwrap().get("property").unwrap()));

    let mut grid = Grid::new();
    grid.set(2, 1, record()).unwrap();
    assert!(is_record(grid.get(2, 1).unwrap()));

    let mut table = Table::new(&["A"]).unwrap();
    table.push_row(vec![record()]).unwrap();
    assert!(is_record(table.get(0, table.field_id("A").unwrap()).unwrap()));

    let list = List::from_slots([record()]).unwrap();
    assert!(is_record(list.get(0).unwrap()));

    let mut array = Array::new(1, 1).unwrap();
    array.set(0, 0, record()).unwrap();
    assert!(is_record(array.get(0, 0).unwrap()));
    // Named items are built in step 2.
}

#[test]
fn r31_moving_a_slot_moves_the_whole_record() {
    let mut list = List::from_slots([record()]).unwrap();
    let moved = list.remove(0).unwrap();
    let mut object = Object::new();
    object.set("moved", moved).unwrap();
    assert!(is_record(object.get("moved").unwrap()));

    let mut grid = Grid::new();
    grid.set(0, 0, record()).unwrap();
    let old = grid.set(0, 0, Slot::empty()).unwrap().unwrap();
    assert!(is_record(&old));
    assert!(grid.get(0, 0).is_none());
}

#[test]
fn r31_copying_a_slot_copies_the_whole_record() {
    let mut doc = document_with_ids(3, 9);
    let id = doc.add_block();
    doc.set_property(id, "a", record()).unwrap();
    let copy = doc.block(id).unwrap().get("a").unwrap().clone();
    doc.set_property(id, "b", copy).unwrap();
    assert!(is_record(doc.block(id).unwrap().get("b").unwrap()));
}

#[test]
fn r31_deleting_a_slot_hands_back_the_whole_record() {
    let mut doc = document_with_ids(3, 9);
    let id = doc.add_block();
    doc.set_property(id, "a", record()).unwrap();
    assert!(is_record(&doc.remove_property(id, "a").unwrap().unwrap()));
    assert!(doc.block(id).unwrap().get("a").is_none());
}

#[test]
fn r32_any_slot_can_hold_a_formula() {
    let mut doc = Document::new();
    let id = doc.add_block();
    let at = Address::block(id).then(Step::Key(doc.keys.intern("total")));
    let formula = doc.compile("=1+1", &at, &Functions::new()).unwrap();
    doc.set_property(id, "total", Slot::from(formula.clone())).unwrap();
    let slot = doc.block(id).unwrap().get("total").unwrap();
    assert!(slot.compiled().is_some_and(|stored| stored.same_tree(&formula)));
    // Its value isn't stored and isn't a typed value (R33).
    assert!(slot.value().is_none());
}

#[test]
fn r33_a_slot_has_no_place_for_a_formula_result() {
    // A slot is exactly input, style id and validation id: nothing else to fill.
    let Slot {
        input,
        style,
        validation,
    } = record();
    assert!(matches!(input, Input::Value(_)));
    assert!(style.is_some() && validation.is_some());
}

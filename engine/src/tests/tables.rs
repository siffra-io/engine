//! R43, R62, R64, R73: the Table row order list, references by position, and
//! row and column looks.

use super::PushRow;
use crate::document::DATA;
use crate::*;

fn number(n: f64) -> Slot {
    Slot::new(Value::number(n))
}

fn text(t: &str) -> Slot {
    Slot::new(Value::text(t))
}

fn text_of(slot: Option<&Slot>) -> String {
    match slot.and_then(Slot::value) {
        Some(Value::Literal(Literal::Text(t))) => t.to_string(),
        other => panic!("not text: {other:?}"),
    }
}

/// `Name` and `Price`: Pen 2, Ink 7, Pad 4.
fn orders() -> (Table, FieldId, FieldId) {
    let mut table = Table::new(&["Name", "Price"]).unwrap();
    for (name, price) in [("Pen", 2.0), ("Ink", 7.0), ("Pad", 4.0)] {
        table.push_row(vec![text(name), number(price)]).unwrap();
    }
    let name = table.field_id("Name").unwrap();
    let price = table.field_id("Price").unwrap();
    (table, name, price)
}

fn names(table: &Table, field: FieldId) -> Vec<String> {
    (0..table.row_count())
        .map(|row| text_of(table.get(row, field)))
        .collect()
}

#[test]
fn r73_an_inserted_row_goes_in_by_the_row_order_list() {
    let (mut table, name, _) = orders();
    let ink = table.get(1, name).unwrap() as *const Slot;
    table.insert_row(1, vec![text("Cap"), number(1.0)]).unwrap();
    assert_eq!(names(&table, name), ["Pen", "Cap", "Ink", "Pad"]);
    // The rows after it didn't move in memory.
    assert!(std::ptr::eq(table.get(2, name).unwrap(), ink));
    table.insert_row(4, vec![text("Box"), number(3.0)]).unwrap();
    assert_eq!(names(&table, name), ["Pen", "Cap", "Ink", "Pad", "Box"]);
    assert_eq!(
        table.insert_row(9, vec![text("X"), number(0.0)]),
        Err(EngineError::OutOfRange)
    );
    assert_eq!(table.insert_row(0, vec![text("X")]), Err(EngineError::InvalidShape));
}

#[test]
fn r73_a_deleted_row_leaves_the_others_in_place() {
    let (mut table, name, _) = orders();
    let pad = table.get(2, name).unwrap() as *const Slot;
    let removed = table.take_rows(0, 1).unwrap().remove(0).cells;
    assert_eq!(text_of(removed.first()), "Pen");
    assert_eq!(names(&table, name), ["Ink", "Pad"]);
    assert!(std::ptr::eq(table.get(1, name).unwrap(), pad));
    // A later insert reuses the free seat.
    table.insert_row(0, vec![text("Cap"), number(1.0)]).unwrap();
    assert_eq!(names(&table, name), ["Cap", "Ink", "Pad"]);
    assert!(std::ptr::eq(table.get(2, name).unwrap(), pad));
}

#[test]
fn r73_a_sort_changes_only_the_row_order_list() {
    let (mut table, name, price) = orders();
    let ink = table.get(1, name).unwrap() as *const Slot;
    table.sort_rows(price, false, &[]).unwrap();
    assert_eq!(names(&table, name), ["Pen", "Pad", "Ink"]);
    assert!(std::ptr::eq(table.get(2, name).unwrap(), ink));
    table.sort_rows(price, true, &[]).unwrap();
    assert_eq!(names(&table, name), ["Ink", "Pad", "Pen"]);
    table.sort_rows(name, false, &[]).unwrap();
    assert_eq!(names(&table, name), ["Ink", "Pad", "Pen"]);
    assert_eq!(table.sort_rows(FieldId(9), false, &[]), Err(EngineError::MissingField));
}

#[test]
fn r73_rows_can_be_put_in_a_given_order() {
    let (mut table, name, _) = orders();
    table.reorder_rows(&[2, 0, 1]).unwrap();
    assert_eq!(names(&table, name), ["Pad", "Pen", "Ink"]);
    for wrong in [&[0, 1][..], &[0, 0, 1], &[0, 1, 3], &[0, 1, 2, 3]] {
        assert_eq!(table.reorder_rows(wrong), Err(EngineError::InvalidShape), "{wrong:?}");
    }
    assert_eq!(names(&table, name), ["Pad", "Pen", "Ink"]);
}

#[test]
fn r73_fields_still_work_through_the_row_order_list() {
    let (mut table, name, price) = orders();
    table.take_rows(1, 1).unwrap();
    table.insert_row(0, vec![text("Cap"), number(1.0)]).unwrap();
    let note = table.add_field("Note").unwrap();
    assert!(table.get(0, note).unwrap().value().unwrap().is_empty());
    assert_eq!(names(&table, name), ["Cap", "Pen", "Pad"]);
    table.set(1, price, number(3.0)).unwrap();
    table.set(2, name, text("Pin")).unwrap();
    assert_eq!(names(&table, name), ["Cap", "Pen", "Pin"]);
}

#[test]
fn r43_a_table_reference_stays_on_the_field_id_and_the_current_position() {
    let (table, name, _) = orders();
    let mut doc = Document::new();
    let id = doc.add_block();
    doc.set_block_name(id, "Orders").unwrap();
    doc.set_property(id, DATA, Slot::new(table.clone().into())).unwrap();
    let data = doc.keys.intern(DATA);
    let second = Address::block(id).then(Step::Key(data)).then(Step::Field(name, 1));
    let named = doc.add_named_reference("Second", second.clone()).unwrap();
    let read = |doc: &Document| match doc.reach(&Address::name(named)).unwrap() {
        Reached::Slot(slot) => text_of(Some(slot)),
        other => panic!("not a slot: {other:?}"),
    };
    assert_eq!(read(&doc), "Ink");

    // After a sort (Pen, Pad, Ink), position 2 holds another row, like Excel.
    let mut sorted = table.clone();
    sorted.sort_rows(name, true, &[]).unwrap();
    doc.set_property(id, DATA, Slot::new(sorted.into())).unwrap();
    assert_eq!(read(&doc), "Pad");

    // An insert (Cap, Pen, Ink, Pad) doesn't shift it either.
    let mut grown = table;
    grown.insert_row(0, vec![text("Cap"), number(1.0)]).unwrap();
    doc.set_property(id, DATA, Slot::new(grown.into())).unwrap();
    assert_eq!(read(&doc), "Pen");
    match &doc.named_item(named).unwrap().content {
        Named::Reference(reference) => assert_eq!(reference.target, second),
        Named::Value(_) => panic!("not a reference"),
    }
}

#[test]
fn r62_a_table_rows_style_and_height_move_with_the_row() {
    let (mut table, name, price) = orders();
    table.set_row_style(1, Some(StyleId(7))).unwrap();
    table.set_row_height(1, Some(10)).unwrap();
    assert_eq!(names(&table, name)[1], "Ink");
    table.sort_rows(price, true, &[]).unwrap();
    // Ink is first now, and its style and height came with it.
    assert_eq!(table.row_style(0), Some(StyleId(7)));
    assert_eq!(table.row_height(0), Some(10));
    assert_eq!(table.row_style(1), None);
    table.insert_row(0, vec![text("Cap"), number(1.0)]).unwrap();
    assert_eq!(table.row_style(0), None);
    assert_eq!(table.row_style(1), Some(StyleId(7)));
    table.take_rows(1, 1).unwrap();
    // A reused seat starts with no style.
    table.insert_row(0, vec![text("Box"), number(1.0)]).unwrap();
    assert!((0..table.row_count()).all(|row| table.row_style(row).is_none()));
    assert_eq!(table.set_row_style(9, Some(StyleId(1))), Err(EngineError::OutOfRange));
}

#[test]
fn r62_a_tables_column_style_and_width_are_kept_by_field_id() {
    let (mut table, name, price) = orders();
    table.set_field_style(price, Some(StyleId(3))).unwrap();
    table.set_field_width(price, Some(28)).unwrap();
    table.sort_rows(price, true, &[]).unwrap();
    assert_eq!(table.field_style(price), Some(StyleId(3)));
    assert_eq!(table.field_width(price), Some(28));
    assert_eq!(table.field_style(name), None);
    assert_eq!(
        table.set_field_style(FieldId(9), Some(StyleId(1))),
        Err(EngineError::MissingField)
    );
    assert_eq!(
        table.set_field_width(FieldId(9), Some(1)),
        Err(EngineError::MissingField)
    );
}

#[test]
fn r64_a_table_holds_sizes_in_4px_units() {
    let (mut table, name, _) = orders();
    table.set_row_height(0, Some(8)).unwrap();
    table.set_field_width(name, Some(28)).unwrap();
    assert_eq!(table.row_height(0), Some(8));
    assert_eq!(table.field_width(name), Some(28));
    assert_eq!(table.set_row_height(1, None).unwrap(), None);
}

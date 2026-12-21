use super::{PushRow, recalc::Sheet};
use crate::same::same_value;
use crate::shapes::shaped;
use crate::*;

fn sheet() -> Sheet {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    sheet
}

#[test]
fn or_evaluates_later_arguments_and_preserves_error_sources() {
    let mut sheet = sheet();
    sheet
        .functions
        .define(
            "TESTFAIL",
            Definition {
                max: Some(0),
                body: Some(|_| Err(EngineError::OutOfRange)),
                ..Definition::default()
            },
        )
        .unwrap();
    sheet.put("A1", "=OR(TRUE,TESTFAIL())");
    sheet.put("A2", "=OR(TRUE,1/0)");
    sheet.put("A3", "=OR(TRUE,0,NA())");
    sheet.put("B1", "=TRUE");
    sheet.put("C1", "=NA()");
    sheet.put("B2", "=1/0");
    sheet.put("D1", "=OR(B1:C2)");
    assert!(sheet.recalc().done);

    assert!(matches!(sheet.answer("A1"), Err(EngineError::OutOfRange)));
    assert_eq!(sheet.error("A2").kind, ErrorKind::Div0);
    assert_eq!(sheet.error("A3").kind, ErrorKind::Value);
    assert!(same_value(&sheet.value("D1"), &sheet.value("C1")));
}

#[test]
fn or_reduces_immediate_list_items_and_counts_blanks_as_false() {
    let mut sheet = sheet();
    let list = |values: Vec<Value>| -> Value { List::from_slots(values.into_iter().map(Slot::new)).unwrap().into() };
    sheet.put_value("A1", list(vec![Value::boolean(false), Value::Empty]));
    sheet.put_value("A2", list(vec![Value::Empty, Value::boolean(true)]));
    sheet.put_value(
        "A3",
        list(vec![Value::boolean(true), list(vec![Value::boolean(false)])]),
    );
    sheet.put_value("A4", List::new().into());
    sheet.put("B1", "=OR(A1)");
    sheet.put("B2", "=OR(A2)");
    sheet.put("B3", "=OR(A3)");
    sheet.put("B4", "=OR(A4)");
    sheet.put("B5", "=OR(A4,TRUE)");
    assert!(sheet.recalc().done);

    assert!(same_value(&sheet.value("B1"), &Value::boolean(false)));
    assert!(same_value(&sheet.value("B2"), &Value::boolean(true)));
    assert_eq!(sheet.error("B3").kind, ErrorKind::Value);
    assert_eq!(sheet.error("B4").kind, ErrorKind::Value);
    assert!(same_value(&sheet.value("B5"), &Value::boolean(true)));
}

#[test]
fn or_reduces_a_table_column_and_an_explicit_spill() {
    let mut sheet = sheet();
    let orders = sheet.doc.add_block();
    sheet.doc.set_block_name(orders, "Orders").unwrap();
    let mut table = Table::new(&["Flag"]).unwrap();
    for flag in [true, false, true, true, false] {
        table.push_row(vec![Slot::new(Value::boolean(flag))]).unwrap();
    }
    sheet
        .doc
        .set_property(orders, crate::document::DATA, Slot::new(table.into()))
        .unwrap();
    sheet.put("A1", "=SPILL({FALSE;TRUE})");
    sheet.put("B1", "=OR(Orders[Flag])");
    sheet.put("B2", "=OR(A1#)");
    assert!(sheet.recalc().done);
    assert!(same_value(&sheet.value("B1"), &Value::boolean(true)));
    assert!(same_value(&sheet.value("B2"), &Value::boolean(true)));
}

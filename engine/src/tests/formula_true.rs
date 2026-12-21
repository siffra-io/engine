use super::recalc::Sheet;
use crate::shapes::shaped;
use crate::value::{Literal, Value};

#[test]
fn true_returns_a_scalar_boolean_and_composes_with_not() {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    sheet.put("A1", "=TRUE()");
    sheet.put("A2", "=true()");
    sheet.put("A3", "=NOT(TRUE())");
    sheet.put("A4", "=TRUE()=TRUE");
    assert!(sheet.recalc().done);
    for (at, expected) in [("A1", true), ("A2", true), ("A3", false), ("A4", true)] {
        assert!(matches!(sheet.value(at), Value::Literal(Literal::Boolean(actual)) if actual == expected));
    }
}

//! R136/F1/F2: typed trigonometry through the public byte API.
use super::formula_math::{evaluate, number};
use super::wire::Page;
use crate::*;

#[test]
fn trigonometry_uses_radians_and_mathematical_domains() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    for (text, n) in [
        ("=SIN(0)", 0.0),
        ("=COS(0)", 1.0),
        ("=TAN(0)", 0.0),
        ("=ASIN(0)", 0.0),
        ("=ACOS(1)", 0.0),
        ("=ATAN(0)", 0.0),
        ("=SINH(0)", 0.0),
        ("=COSH(0)", 1.0),
        ("=TANH(0)", 0.0),
        ("=ASINH(0)", 0.0),
        ("=ACOSH(1)", 0.0),
        ("=ATANH(0)", 0.0),
        ("=SEC(0)", 1.0),
        ("=SECH(0)", 1.0),
        ("=DEGREES(PI())", 180.0),
        ("=RADIANS(180)", std::f64::consts::PI),
        ("=SQRTPI(0)", 0.0),
    ] {
        number(&evaluate(&mut page, &at, text), n);
    }
    for (text, kind) in [
        ("=ACOS(2)", ErrorKind::Num),
        ("=ASIN(-2)", ErrorKind::Num),
        ("=ACOSH(0)", ErrorKind::Num),
        ("=ATANH(1)", ErrorKind::Num),
        ("=ACOTH(1)", ErrorKind::Num),
        ("=COT(0)", ErrorKind::Div0),
        ("=CSC(0)", ErrorKind::Div0),
        ("=COTH(0)", ErrorKind::Div0),
        ("=CSCH(0)", ErrorKind::Div0),
        ("=SQRTPI(-1)", ErrorKind::Num),
        ("=SIN(TRUE)", ErrorKind::Value),
        ("=COS(\"0\")", ErrorKind::Value),
    ] {
        assert_eq!(evaluate(&mut page, &at, text).error_kind(), Some(kind), "{text}");
    }
}

#[test]
fn f1_grid91_transforms_keep_kind_positions_and_error_sources() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[(0, 1, "=1/0")]);
    let at = page.cell(block, 0, 8);
    let original = evaluate(&mut page, &at, "=B1");
    let input = List::from_slots([
        Slot::new(Value::number(0.0)),
        Slot::new(List::new().into()),
        Slot::new(original.clone()),
        Slot::new(Value::number(0.0)),
    ])
    .unwrap();
    page.apply(vec![Operation::SetValue {
        at: page.cell(block, 0, 0),
        value: input.into(),
    }]);
    let Value::List(result) = evaluate(&mut page, &at, "=COS(A1)") else {
        panic!("List")
    };
    assert_eq!(result.len(), 4);
    number(result.get(0).and_then(Slot::value).unwrap(), 1.0);
    number(result.get(3).and_then(Slot::value).unwrap(), 1.0);
    assert_eq!(
        result.get(1).and_then(Slot::value).unwrap().error_kind(),
        Some(ErrorKind::Value)
    );
    assert!(crate::same::same_value(
        result.get(2).and_then(Slot::value).unwrap(),
        &original
    ));
    let Value::Array(result) = evaluate(&mut page, &at, "=SIN({0,0;0,0})") else {
        panic!("Array")
    };
    assert_eq!((result.rows(), result.columns()), (2, 2));
}

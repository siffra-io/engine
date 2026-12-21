//! R215/F1-F3/R89: every complex function obeys typed and positional boundaries.
use super::formula_math::evaluate;
use super::wire::Page;
use crate::*;

const TRANSFORMS: &[&str] = &[
    "COMPLEX(A1,2)",
    "IMREAL(A1)",
    "IMAGINARY(A1)",
    "IMABS(A1)",
    "IMARGUMENT(A1)",
    "IMCONJUGATE(A1)",
    "IMSUB(A1,2)",
    "IMDIV(A1,2)",
    "IMPOWER(A1,2)",
    "IMSQRT(A1)",
    "IMEXP(A1)",
    "IMLN(A1)",
    "IMLOG10(A1)",
    "IMLOG2(A1)",
    "IMSIN(A1)",
    "IMCOS(A1)",
    "IMTAN(A1)",
    "IMSINH(A1)",
    "IMCOSH(A1)",
    "IMCOT(A1)",
    "IMCSC(A1)",
    "IMCSCH(A1)",
    "IMSEC(A1)",
    "IMSECH(A1)",
];

#[test]
fn r215_every_complex_transform_preserves_shape_and_nested_error_positions() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    let source = evaluate(&mut page, &at, "=1/0");
    for value in [
        Value::from(List::new()),
        List::from_slots([Slot::new(Value::number(1.0))]).unwrap().into(),
        Array::from_rows(vec![vec![Slot::new(Value::number(1.0)); 2]; 2])
            .unwrap()
            .into(),
    ] {
        page.apply(vec![Operation::SetValue {
            at: page.cell(block, 0, 0),
            value: value.clone(),
        }]);
        for call in TRANSFORMS {
            let result = evaluate(&mut page, &at, &format!("={call}"));
            match (&value, result) {
                (Value::List(a), Value::List(b)) => assert_eq!(a.len(), b.len(), "{call}"),
                (Value::Array(a), Value::Array(b)) => {
                    assert_eq!((a.rows(), a.columns()), (b.rows(), b.columns()), "{call}")
                }
                (_, result) => panic!("{call}: {result:?}"),
            }
        }
    }
    page.apply(vec![Operation::SetValue {
        at: page.cell(block, 0, 0),
        value: List::from_slots([
            Slot::new(Value::number(1.0)),
            Slot::new(Object::new().into()),
            Slot::new(source.clone()),
        ])
        .unwrap()
        .into(),
    }]);
    for call in TRANSFORMS {
        let Value::List(result) = evaluate(&mut page, &at, &format!("={call}")) else {
            panic!("{call}")
        };
        assert_eq!(result.len(), 3);
        assert_eq!(
            result.get(1).and_then(Slot::value).unwrap().error_kind(),
            Some(ErrorKind::Value),
            "{call}"
        );
        let Value::Error(error) = result.get(2).and_then(Slot::value).unwrap() else {
            panic!("{call}")
        };
        let Value::Error(original) = &source else {
            panic!("source")
        };
        assert_eq!(error.as_ref(), original.as_ref(), "{call}");
    }
}

#[test]
fn r215_all_complex_functions_reject_non_numeric_kinds_and_keep_source_errors() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    let mut calls = TRANSFORMS.to_vec();
    calls.extend(["IMSUM(A1)", "IMPRODUCT(A1)"]);
    for value in [
        Value::boolean(true),
        Value::Literal(Literal::Date(1.0)),
        Value::Literal(Literal::Time(1.0)),
        Value::Literal(Literal::DateTime(1.0)),
        Value::Literal(Literal::Duration(1.0)),
        Object::new().into(),
        Table::new(&["x"]).unwrap().into(),
    ] {
        page.apply(vec![Operation::SetValue {
            at: page.cell(block, 0, 0),
            value,
        }]);
        for call in &calls {
            assert_eq!(
                evaluate(&mut page, &at, &format!("={call}")).error_kind(),
                Some(ErrorKind::Value),
                "{call}"
            );
        }
    }
    let source = evaluate(&mut page, &at, "=1/0");
    page.apply(vec![Operation::SetValue {
        at: page.cell(block, 0, 0),
        value: source.clone(),
    }]);
    let Value::Error(original) = source else {
        panic!("source")
    };
    for call in calls {
        let Value::Error(error) = evaluate(&mut page, &at, &format!("={call}")) else {
            panic!("{call}")
        };
        assert_eq!(error.as_ref(), original.as_ref(), "{call}");
    }
}

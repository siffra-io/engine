//! F1/F2 and R84: numeric collections through bytes.

use super::formula_math::{evaluate, number};
use super::wire::Page;
use crate::*;

#[test]
fn f1_unary_math_preserves_iterables_and_f2_keeps_nested_errors_in_place() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 1);
    let input = page.cell(block, 0, 0);
    let nested = List::from_slots(
        [Value::number(-2.0), List::new().into(), Value::number(3.0)]
            .into_iter()
            .map(Slot::new),
    )
    .unwrap();
    page.apply(vec![Operation::SetValue {
        at: input,
        value: nested.into(),
    }]);
    let Value::List(list) = evaluate(&mut page, &at, "=ABS(A1)") else {
        panic!("lost List")
    };
    number(list.get(0).and_then(Slot::value).unwrap(), 2.0);
    assert_eq!(
        list.get(1).and_then(Slot::value).unwrap().error_kind(),
        Some(ErrorKind::Value)
    );
    number(list.get(2).and_then(Slot::value).unwrap(), 3.0);
    for (formula, rows, columns) in [("=ABS({-1})", 1, 1), ("=ABS({-1,2;-3,4})", 2, 2)] {
        let Value::Array(array) = evaluate(&mut page, &at, formula) else {
            panic!("lost Array")
        };
        assert_eq!((array.rows(), array.columns()), (rows, columns));
    }
}

#[test]
fn math_transforms_only_the_first_parameter_and_rejects_iterable_controls() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 1);
    for name in [
        "ROUND",
        "ROUNDUP",
        "ROUNDDOWN",
        "TRUNC",
        "MOD",
        "QUOTIENT",
        "POWER",
        "LOG",
        "MROUND",
        "CEILING",
        "FLOOR",
        "CEILING.MATH",
        "FLOOR.MATH",
        "CEILING.PRECISE",
        "FLOOR.PRECISE",
        "ISO.CEILING",
    ] {
        let value = evaluate(&mut page, &at, &format!("={name}([2,4],2)"));
        assert!(matches!(value, Value::List(ref l) if l.len() == 2), "{name}: {value:?}");
        let value = evaluate(&mut page, &at, &format!("={name}({{2,4}},2)"));
        assert!(
            matches!(value, Value::Array(ref a) if (a.rows(),a.columns()) == (1,2)),
            "{name}: {value:?}"
        );
        for arguments in ["2,[1,2]", "{2,4},{1,2}"] {
            let value = evaluate(&mut page, &at, &format!("={name}({arguments})"));
            assert_eq!(value.error_kind(), Some(ErrorKind::Value), "{name}: {value:?}");
            let Value::Error(error) = value else { unreachable!() };
            assert_eq!(error.reason.as_ref().unwrap().argument, 2);
        }
    }
    for name in ["CEILING.MATH", "FLOOR.MATH"] {
        assert_eq!(
            evaluate(&mut page, &at, &format!("={name}(-3,2,[0,1])")).error_kind(),
            Some(ErrorKind::Value)
        );
    }
    let Value::Array(array) = evaluate(&mut page, &at, "=ROUND({1.25,#N/A,\"2\"},1)") else {
        panic!("lost shape")
    };
    number(array.get(0, 0).and_then(Slot::value).unwrap(), 1.3);
    assert_eq!(
        array.get(0, 1).and_then(Slot::value).unwrap().error_kind(),
        Some(ErrorKind::NotAvailable)
    );
    assert_eq!(
        array.get(0, 2).and_then(Slot::value).unwrap().error_kind(),
        Some(ErrorKind::Value)
    );
}

#[test]
fn r84_math_results_stay_contained_until_explicitly_spilled() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[(0, 2, "=ROUND({1.25;2.35},1)")]);
    let at = page.cell(block, 0, 1);
    assert!(matches!(evaluate(&mut page, &at, "=C1"), Value::Array(a) if a.rows()==2));
    assert!(matches!(evaluate(&mut page, &at, "=C2"), Value::Empty));
    page.apply(vec![Operation::SetFormula {
        at: page.cell(block, 0, 2),
        text: "=SPILL(ROUND({1.25;2.35},1))".into(),
    }]);
    number(&evaluate(&mut page, &at, "=C2"), 2.4);
    assert!(matches!(evaluate(&mut page, &at, "=C1#"), Value::Array(a) if a.rows()==2));
}

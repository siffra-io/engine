//! R215: the shared complex parser/printer and typed, contained formula results.
use super::formula_math::{evaluate, number};
use super::wire::Page;
use crate::*;

fn text(value: Value, expected: &str) {
    assert!(
        matches!(&value,Value::Literal(Literal::Text(t)) if t.as_ref()==expected),
        "{value:?}, wanted {expected}"
    );
}

#[test]
fn r215_complex_arithmetic_keeps_suffix_and_real_inputs() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    for (formula, expected) in [
        ("=COMPLEX(3,4)", "3+4i"),
        ("=COMPLEX(0,-1,\"j\")", "-j"),
        ("=IMSUM(\"3+4j\",2)", "5+4j"),
        ("=IMSUB(\"3+4i\",\"1-2i\")", "2+6i"),
        ("=IMPRODUCT(\"3+4i\",\"1-2i\")", "11-2i"),
        ("=IMDIV(\"3+4i\",\"1-2i\")", "-1+2i"),
        ("=IMCONJUGATE(\"3+4j\")", "3-4j"),
    ] {
        text(evaluate(&mut page, &at, formula), expected);
    }
    number(&evaluate(&mut page, &at, "=IMABS(\"3+4i\")"), 5.0);
    number(&evaluate(&mut page, &at, "=IMREAL(2)"), 2.0);
    number(&evaluate(&mut page, &at, "=IMAGINARY(\"-i\")"), -1.0);
}

#[test]
fn r215_complex_types_domains_and_existing_errors_are_distinct() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    for formula in [
        "=IMSUM(\"i\",\"j\")",
        "=IMSUM(\"3+0i\",\"j\")",
        "=IMREAL(TRUE)",
        "=COMPLEX(\"3\",4)",
        "=IMPOWER(\"i\",[1,2])",
        "=IMSUB(\"i\",[1,2])",
        "=COMPLEX(1,2,\"I\")",
    ] {
        assert_eq!(
            evaluate(&mut page, &at, formula).error_kind(),
            Some(ErrorKind::Value),
            "{formula}"
        );
    }
    for formula in ["=IMREAL(\"word\")", "=IMREAL(\"1e999i\")", "=IMDIV(1,0)", "=IMLN(0)"] {
        assert_eq!(
            evaluate(&mut page, &at, formula).error_kind(),
            Some(ErrorKind::Num),
            "{formula}"
        );
    }
    assert_eq!(
        evaluate(&mut page, &at, "=IMARGUMENT(0)").error_kind(),
        Some(ErrorKind::Div0)
    );
    assert_eq!(
        evaluate(&mut page, &at, "=IMREAL(1/0)").error_kind(),
        Some(ErrorKind::Div0)
    );
}

#[test]
fn r215_complex_maps_first_input_and_reduces_every_immediate_item() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    let nested = List::from_slots([
        Slot::new(Value::text("3+4i")),
        Slot::new(List::new().into()),
        Slot::new(Value::text("-i")),
    ])
    .unwrap();
    page.apply(vec![Operation::SetValue {
        at: page.cell(block, 0, 0),
        value: nested.into(),
    }]);
    let value = evaluate(&mut page, &at, "=IMREAL(A1)");
    let Value::List(list) = value else { panic!("{value:?}") };
    number(list.get(0).unwrap().value().unwrap(), 3.0);
    assert_eq!(
        list.get(1).unwrap().value().unwrap().error_kind(),
        Some(ErrorKind::Value)
    );
    number(list.get(2).unwrap().value().unwrap(), 0.0);
    text(evaluate(&mut page, &at, "=IMSUM([\"1+i\",\"2-i\"],{3,4})"), "10");
    text(evaluate(&mut page, &at, "=IMPRODUCT([\"i\",2],{3,4})"), "24i");
    assert_eq!(
        evaluate(&mut page, &at, "=IMSUM(A1)").error_kind(),
        Some(ErrorKind::Value)
    );
}

#[test]
fn r215_complex_scaled_division_square_root_and_log_stay_finite() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    for n in ["1e300", "1e-300", "1e308", "1e-320"] {
        text(
            evaluate(&mut page, &at, &format!("=IMDIV(\"{n}+{n}i\",\"{n}+{n}i\")")),
            "1",
        );
        for name in ["IMSQRT", "IMLN"] {
            let value = evaluate(&mut page, &at, &format!("={name}(\"{n}+{n}i\")"));
            assert!(
                matches!(value, Value::Literal(Literal::Text(_))),
                "{name} {n}: {value:?}"
            );
        }
    }
    text(evaluate(&mut page, &at, "=IMSQRT(-4)"), "2i");
    text(evaluate(&mut page, &at, "=IMSQRT(\"-4-0i\")"), "2i");
    text(evaluate(&mut page, &at, "=IMPOWER(-4,1.5)"), "-8i");
    text(evaluate(&mut page, &at, "=IMPOWER(-4,-0.5)"), "-0.5i");
    text(
        evaluate(&mut page, &at, "=IMDIV(\"1e308\",\"0.5+0.5i\")"),
        "1E+308-1E+308i",
    );
    text(evaluate(&mut page, &at, "=IMTAN(\"1+400i\")"), "i");
    text(evaluate(&mut page, &at, "=IMCOT(\"1+400i\")"), "-i");
    text(evaluate(&mut page, &at, "=IMPOWER(\"i\",1e308)"), "1");
    text(evaluate(&mut page, &at, "=IMPOWER(-1,-1e308)"), "1");
}

#[test]
fn r215_complex_retains_small_coefficients_and_rejects_true_overflow() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    // Principal log(1+iy) has real part log1p(y*y)/2, not zero.
    text(evaluate(&mut page, &at, "=IMLN(\"1+1e-10i\")"), "5E-21+0.0000000001i");
    text(evaluate(&mut page, &at, "=IMCOT(\"1e-300i\")"), "-1E+300i");
    text(evaluate(&mut page, &at, "=IMCSC(\"1e-300i\")"), "-1E+300i");
    assert_eq!(
        evaluate(&mut page, &at, "=IMEXP(\"710+i\")").error_kind(),
        Some(ErrorKind::Num)
    );
    for formula in ["=IMSEC(\"1+720i\")", "=IMEXP(\"-740+i\")", "=IMSIN(\"1+710i\")"] {
        let value = evaluate(&mut page, &at, formula);
        assert!(
            matches!(value,Value::Literal(Literal::Text(ref t)) if t.as_ref()!="0"),
            "{formula}: {value:?}"
        );
    }
}

#[test]
fn r215_complex_range_changes_recalculate_and_undo_without_automatic_spill() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[(0, 0, "3+4i"), (1, 0, "2-i")]);
    let at = page.cell(block, 0, 8);
    page.apply(vec![Operation::SetFormula {
        at: page.cell(block, 0, 2),
        text: "=IMCONJUGATE(A1:A2)".into(),
    }]);
    let Value::Array(values) = evaluate(&mut page, &at, "=C1") else {
        panic!("Array")
    };
    assert_eq!((values.rows(), values.columns()), (2, 1));
    text(values.get(0, 0).and_then(Slot::value).unwrap().clone(), "3-4i");
    assert!(evaluate(&mut page, &at, "=C2").is_empty());
    let changed = page.apply(vec![Operation::SetValue {
        at: page.cell(block, 0, 0),
        value: Value::text("5+i"),
    }]);
    let Value::Array(values) = evaluate(&mut page, &at, "=C1") else {
        panic!("Array")
    };
    text(values.get(0, 0).and_then(Slot::value).unwrap().clone(), "5-i");
    assert!(matches!(page.send(Request::Undo(changed.record)), Reply::Undo(Ok(_))));
    let Value::Array(values) = evaluate(&mut page, &at, "=C1") else {
        panic!("Array")
    };
    text(values.get(0, 0).and_then(Slot::value).unwrap().clone(), "3-4i");
    assert!(evaluate(&mut page, &at, "=C2").is_empty());
}

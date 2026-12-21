//! R210: numbered totals reuse the ordinary typed reducers through the byte API.
use super::formula_math::{evaluate, number};
use super::wire::Page;
use crate::*;

#[test]
fn r210_all_total_codes_use_existing_numeric_contracts() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid(
        "Sheet",
        &[(0, 0, "2"), (1, 0, "4"), (2, 0, "4"), (3, 0, "8"), (4, 0, "12")],
    );
    let at = p.cell(b, 0, 9);
    let expected = [
        6.,
        5.,
        5.,
        12.,
        2.,
        3072.,
        4.,
        12.8_f64.sqrt(),
        30.,
        16.,
        12.8,
        4.,
        4.,
        8.,
        4.,
        4.,
        4.,
        4.,
        4.,
    ];
    for (index, expected) in expected.into_iter().enumerate() {
        let code = index + 1;
        let k = match code {
            14 | 15 | 17 | 19 => ",2",
            16 | 18 => ",0.5",
            _ => "",
        };
        let result = evaluate(&mut p, &at, &format!("=AGGREGATE({code},0,A1:A5{k})"));
        assert!(
            matches!(result,Value::Literal(Literal::Number(n)) if (n-expected).abs()<=1e-13*expected.abs()),
            "code {code}: {result:?}"
        );
        if code <= 11 {
            for code in [code, code + 100] {
                let result = evaluate(&mut p, &at, &format!("=SUBTOTAL({code},A1:A5)"));
                assert!(
                    matches!(result,Value::Literal(Literal::Number(n)) if (n-expected).abs()<=1e-13*expected.abs()),
                    "code {code}: {result:?}"
                );
            }
        }
    }
}

#[test]
fn r210_totals_accept_immediate_iterables_without_coercion_or_implicit_spill() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[]);
    let at = p.cell(b, 0, 9);
    number(&evaluate(&mut p, &at, "=SUBTOTAL(9,[2,4],{6,8},10)"), 30.);
    number(&evaluate(&mut p, &at, "=AGGREGATE(9,0,[2,4],{6,8},10)"), 30.);
    number(&evaluate(&mut p, &at, "=AGGREGATE(2,4,[2,TRUE,\"2\",#N/A])"), 1.);
    number(&evaluate(&mut p, &at, "=AGGREGATE(3,4,[2,TRUE,\"\",#N/A])"), 4.);
    number(&evaluate(&mut p, &at, "=AGGREGATE(3,6,[2,TRUE,\"\",#N/A])"), 3.);
    for formula in [
        "=SUBTOTAL(9,[2,TRUE])",
        "=AGGREGATE(9,6,[2,\"2\"])",
        "=SUBTOTAL({9,9},[2,4])",
        "=AGGREGATE(14,0,[2,4],[1,2])",
    ] {
        assert_eq!(
            evaluate(&mut p, &at, formula).error_kind(),
            Some(ErrorKind::Value),
            "{formula}"
        );
    }
}

#[test]
fn r210_nested_totals_are_skipped_before_reading_and_options_can_include_them() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid(
        "Sheet",
        &[
            (0, 0, "4"),
            (1, 0, "8"),
            (2, 0, "=SUBTOTAL(9,A1:A3)"),
            (3, 0, "=AGGREGATE(9,0,A1:A4)"),
        ],
    );
    for row in [2, 3] {
        number(&p.engine.document().result(&p.cell(b, row, 0)).unwrap().value, 12.);
    }
    let at = p.cell(b, 0, 9);
    number(&evaluate(&mut p, &at, "=SUBTOTAL(9,A:A)"), 12.);
    number(&evaluate(&mut p, &at, "=AGGREGATE(9,0,A1:A4)"), 12.);
    number(&evaluate(&mut p, &at, "=AGGREGATE(9,4,A1:A4)"), 36.);
    p.apply(vec![Operation::SetFormula {
        at: p.cell(b, 2, 0),
        text: "=4+8".into(),
    }]);
    number(&p.engine.document().result(&p.cell(b, 3, 0)).unwrap().value, 24.);
}

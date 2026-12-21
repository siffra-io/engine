//! R210: native containers, provenance, and reference metadata selection.
use super::formula_math::{evaluate, number};
use super::wire::Page;
use crate::*;

#[test]
fn r210_whole_stored_iterables_read_their_slots_but_nested_values_are_rejected() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[]);
    let at = p.cell(b, 0, 9);
    let key = p.engine.document_mut().keys.intern("data");
    let series = p.grid("Series", &[]);
    let data = Address::block(series).then(Step::Key(key));
    p.apply(vec![Operation::SetValue {
        at: data.clone(),
        value: List::from_slots([
            Slot::new(Value::number(2.)),
            Slot::new(Value::number(4.)),
            Slot::empty(),
        ])
        .unwrap()
        .into(),
    }]);
    let total = data.clone().then(Step::Item(2));
    p.apply(vec![Operation::SetFormula {
        at: total.clone(),
        text: "=SUBTOTAL(9,Series.data)".into(),
    }]);
    number(&p.engine.document().result(&total).unwrap().value, 6.);
    number(&evaluate(&mut p, &at, "=SUBTOTAL(9,Series.data)"), 6.);
    let nested = List::from_slots([Slot::new(List::new().into())]).unwrap();
    p.apply(vec![Operation::SetValue {
        at: p.cell(b, 0, 0),
        value: nested.into(),
    }]);
    for formula in ["=SUBTOTAL(9,A1)", "=SUBTOTAL(2,A1)", "=AGGREGATE(3,6,A1)"] {
        assert_eq!(
            evaluate(&mut p, &at, formula).error_kind(),
            Some(ErrorKind::Value),
            "{formula}"
        );
    }
    for value in [List::new().into(), Array::new(0, 2).unwrap().into()] {
        p.apply(vec![Operation::SetValue {
            at: p.cell(b, 0, 0),
            value,
        }]);
        number(&evaluate(&mut p, &at, "=SUBTOTAL(9,A1)"), 0.);
    }
}

#[test]
fn r210_existing_errors_keep_origin_and_reason_unless_explicitly_ignored() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[(0, 0, "=NOT(1)"), (1, 0, "8")]);
    let at = p.cell(b, 0, 9);
    let Value::Error(original) = evaluate(&mut p, &at, "=A1") else {
        panic!()
    };
    for formula in [
        "=SUBTOTAL(9,A1:A2)",
        "=AGGREGATE(9,0,A1:A2)",
        "=AGGREGATE(9,4,A1:A2)",
        "=AGGREGATE(14,0,A1:A2,1)",
    ] {
        let Value::Error(error) = evaluate(&mut p, &at, formula) else {
            panic!("{formula}")
        };
        assert_eq!(error.kind, original.kind);
        assert_eq!(error.origin, original.origin);
        assert_eq!(error.reason, original.reason);
    }
    number(&evaluate(&mut p, &at, "=AGGREGATE(9,2,A1:A2)"), 8.);
    number(&evaluate(&mut p, &at, "=AGGREGATE(14,6,A1:A2,1)"), 8.);
}

#[test]
fn r210_called_builtin_aliases_count_as_totals_but_uncalled_and_shadowed_names_do_not() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid(
        "Sheet",
        &[
            (0, 0, "2"),
            (1, 0, "4"),
            (2, 0, "=LET(fn,SUBTOTAL,fn(9,A1:A3))"),
            (3, 0, "=LET(fn,AGGREGATE,alias,fn,alias(9,0,A1:A4))"),
            (4, 0, "=LET(fn,LET(other,SUBTOTAL,other),fn(9,A1:A5))"),
            (5, 0, "=LET(fn,SUBTOTAL,1)"),
            (6, 0, "=SUBTOTAL"),
            (7, 0, "=LET(fn,SUBTOTAL,LET(fn,SUM,fn(2,4)))"),
            (8, 0, "=LET(fn,SUBTOTAL,LAMBDA(fn,fn(2,4))(SUM))"),
            (9, 0, "=LET(fn,SUBTOTAL,IF(FALSE,fn(9,A1:A2),5))"),
        ],
    );
    for row in [2, 3, 4] {
        number(&p.engine.document().result(&p.cell(b, row, 0)).unwrap().value, 6.);
    }
    let at = p.cell(b, 0, 9);
    number(&evaluate(&mut p, &at, "=SUBTOTAL(9,A1:A6)"), 7.);
    number(&evaluate(&mut p, &at, "=SUBTOTAL(3,A1:A10)"), 6.);
    number(&evaluate(&mut p, &at, "=SUBTOTAL(9,A8:A10)"), 12.);
    // The ordinary uncalled-function error is still a counted scalar value.
    assert_eq!(
        p.engine.document().result(&p.cell(b, 6, 0)).unwrap().value.error_kind(),
        Some(ErrorKind::Calc)
    );
}

#[test]
fn r210_grid_ranges_read_in_row_order_and_classify_each_shared_tree_once() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let mut cells = vec![(0, 0, "1"), (0, 1, "=1/0"), (1, 0, "=NA()"), (1, 1, "2")];
    let filled: Vec<String> = (3..53)
        .map(|row| format!("=LET(fn,SUBTOTAL,x,C{row},fn(9,C1:C2)+x)"))
        .collect();
    let plain: Vec<String> = (3..53).map(|row| format!("=LET(fn,SUM,x,C{row},fn(x,1))")).collect();
    for (row, (filled, plain)) in filled.iter().zip(&plain).enumerate() {
        cells.push((row as u32 + 2, 2, "3"));
        cells.push((row as u32 + 2, 3, filled.as_str()));
        cells.push((row as u32 + 2, 4, plain.as_str()));
    }
    let b = p.grid("Sheet", &cells);
    let at = p.cell(b, 0, 9);
    // Row order: B1's #DIV/0! comes before A2's #N/A.
    assert_eq!(
        evaluate(&mut p, &at, "=SUBTOTAL(9,A1:B2)").error_kind(),
        Some(ErrorKind::Div0)
    );
    number(&evaluate(&mut p, &at, "=AGGREGATE(9,6,A1:B2)"), 3.);
    // Every filled LET alias of SUBTOTAL is a nested total; the SUM ones are data.
    number(&evaluate(&mut p, &at, "=SUBTOTAL(9,D3:E52)"), 200.);
    number(&evaluate(&mut p, &at, "=AGGREGATE(9,4,D3:D52)"), 150.);
    number(&evaluate(&mut p, &at, "=SUBTOTAL(3,C1:E52)"), 100.);
}

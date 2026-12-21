//! Production logic functions, through the engine's byte interface.

use super::wire::Page;
use crate::*;

fn evaluated(page: &mut Page, at: Address, text: &str) -> Value {
    match page.ask(Asked::Evaluate {
        at,
        text: text.into(),
        overrides: Vec::new(),
    }) {
        Ok(Answer::Evaluate(answer)) => answer.value,
        other => panic!("evaluation failed: {other:?}"),
    }
}

#[test]
fn r136_xor_reduces_strict_conditions_and_preserves_error_order_through_bytes() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 0);
    for (text, expected) in [
        ("=XOR(TRUE,FALSE)", true),
        ("=XOR(TRUE,TRUE)", false),
        ("=XOR(TRUE,TRUE,TRUE)", true),
        ("=XOR({TRUE,FALSE;FALSE,TRUE})", false),
        ("=XOR([TRUE,FALSE,TRUE])", false),
        ("=XOR(A2:A4)", false),
    ] {
        assert!(
            matches!(evaluated(&mut page, at.clone(), text), Value::Literal(Literal::Boolean(value)) if value == expected),
            "{text}"
        );
    }
    for (text, expected) in [
        ("=XOR(TRUE,1/0)", ErrorKind::Div0),
        ("=XOR(TRUE,1,#N/A)", ErrorKind::Value),
    ] {
        assert_eq!(
            evaluated(&mut page, at.clone(), text).error_kind(),
            Some(expected),
            "{text}"
        );
    }
}

#[test]
fn r148_production_reference_checks_inspect_self_errors_and_the_first_range_slot() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid(
        "Sheet",
        &[
            (0, 0, "=ISREF(A1)"),
            (1, 0, "=1/0"),
            (2, 0, "7"),
            (0, 1, "=ISFORMULA(B1)"),
            (1, 1, "=ISFORMULA(A2)"),
            (2, 1, "=ISFORMULA(A3:A4)"),
        ],
    );
    let at = page.cell(block, 0, 2);
    for (text, expected) in [
        ("=A1", true),
        ("=B1", true),
        ("=B2", true),
        ("=B3", false),
        ("=ISREF(A2)", true),
        ("=ISREF(A4)", true),
        ("=ISREF(4)", false),
        ("=ISREF({1,2})", false),
        ("=ISREF(1/0)", false),
        ("=ISREF(IF(TRUE,A2,A3))", true), // R209: scalar IF preserves a reference.
    ] {
        assert!(
            matches!(evaluated(&mut page, at.clone(), text), Value::Literal(Literal::Boolean(value)) if value == expected),
            "{text}"
        );
    }
}

#[test]
fn r173_if_aligns_selected_answers_and_grows_past_the_condition_shape() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 0);
    let value = evaluated(&mut page, at.clone(), "=IF({TRUE,FALSE},{1;2;3},{11;12})");
    let Value::Array(array) = value else {
        panic!("Array condition lost its shape")
    };
    assert_eq!((array.rows(), array.columns()), (3, 2));
    assert!(matches!(
        array.get(0, 0).and_then(Slot::value),
        Some(Value::Literal(Literal::Number(1.0)))
    ));
    assert!(matches!(
        array.get(0, 1).and_then(Slot::value),
        Some(Value::Literal(Literal::Number(11.0)))
    ));
    let value = evaluated(&mut page, at, "=IF([TRUE,FALSE],{1,2},0)");
    assert!(matches!(value, Value::Array(array) if (array.rows(),array.columns()) == (2,2)));
}

#[test]
fn r136_r141_not_uses_strict_conditions_and_explains_new_errors_through_bytes() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid(
        "Sheet",
        &[(0, 0, "=NOT(2)"), (1, 0, "=NOT(\"TRUE\")"), (2, 0, "=NOT(TRUE)")],
    );
    for row in [0, 1] {
        let at = page.cell(block, row, 0);
        let Ok(Answer::CellInfo(info)) = page.ask(Asked::CellInfo(at.clone())) else {
            panic!("cell info missing")
        };
        let error = info.error.expect("strict condition error");
        assert_eq!(error.kind, ErrorKind::Value);
        assert_eq!(error.origin, Some(at));
        let reason = error.reason.expect("function diagnostic");
        assert_eq!(reason.function.as_deref(), Some("NOT"));
        assert_eq!(reason.argument, 1);
    }
    let Ok(Answer::Evaluate(answer)) = page.ask(Asked::Evaluate {
        at: page.cell(block, 2, 0),
        text: "=A3".into(),
        overrides: Vec::new(),
    }) else {
        panic!("evaluate missing")
    };
    assert!(matches!(answer.value, Value::Literal(Literal::Boolean(false))));
}

#[test]
fn r141_transforms_explain_generated_item_errors_and_preserve_their_positions() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid(
        "Sheet",
        &[
            (0, 1, "=NOT(A1)"),
            (1, 1, "=ISEVEN(\"2\")"),
            (2, 1, "=ERROR.TYPE(TRUE)"),
        ],
    );
    let nested = List::from_slots([Slot::new(Value::boolean(false))]).unwrap();
    let input = List::from_slots([Slot::new(Value::boolean(true)), Slot::new(nested.into())]).unwrap();
    page.apply(vec![Operation::SetValue {
        at: page.cell(block, 0, 0),
        value: input.into(),
    }]);
    let Ok(Answer::Evaluate(answer)) = page.ask(Asked::Evaluate {
        at: page.cell(block, 0, 1),
        text: "=B1".into(),
        overrides: Vec::new(),
    }) else {
        panic!("transform result missing")
    };
    let Value::List(items) = answer.value else {
        panic!("transform List missing")
    };
    assert!(matches!(
        items.get(0).and_then(Slot::value),
        Some(Value::Literal(Literal::Boolean(false)))
    ));
    let Some(Value::Error(error)) = items.get(1).and_then(Slot::value) else {
        panic!("nested item error missing")
    };
    assert_eq!(error.kind, ErrorKind::Value);
    assert_eq!(error.origin, Some(page.cell(block, 0, 1)));
    let reason = error.reason.as_ref().expect("nested item reason");
    assert_eq!(reason.function.as_deref(), Some("NOT"));
    assert_eq!(reason.argument, 1);
    assert_eq!(reason.received, Some(ValueKind::List));
    for (row, name) in [(1, "ISEVEN"), (2, "ERROR.TYPE")] {
        let Ok(Answer::CellInfo(info)) = page.ask(Asked::CellInfo(page.cell(block, row, 1))) else {
            panic!("error missing")
        };
        let reason = info.error.expect("generated error").reason.expect("generated reason");
        assert_eq!(reason.function.as_deref(), Some(name));
        assert_eq!(reason.argument, 1);
    }
}

#[test]
fn r164_conditions_reject_whole_non_iterables_without_reading_their_contents() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 1);
    let formulas = [
        "=NOT(A1)",
        "=IF(A1,1,0)",
        "=IFS(A1,1,TRUE,0)",
        "=AND(A1,TRUE)",
        "=OR(A1,FALSE)",
        "=XOR(A1,FALSE)",
    ];
    for value in [Object::new().into(), Table::new(&["Value"]).unwrap().into()] {
        page.apply(vec![Operation::SetValue {
            at: page.cell(block, 0, 0),
            value,
        }]);
        for formula in formulas {
            assert_eq!(
                evaluated(&mut page, at.clone(), formula).error_kind(),
                Some(ErrorKind::Value),
                "{formula}"
            );
        }
    }
    for formula in formulas {
        let formula = formula.replace("A1", "Sheet.data");
        assert_eq!(
            evaluated(&mut page, at.clone(), &formula).error_kind(),
            Some(ErrorKind::Value),
            "{formula}"
        );
    }
}

#[test]
fn r163_selectors_keep_the_original_iterable_shape_and_kind() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 0);
    for (formula, expected) in [
        ("=IFERROR({10;#N/A;30},{100;200;300;400;500})", vec![10.0, 200.0, 30.0]),
        ("=IFNA({10;#N/A;30},{100;200;300;400;500})", vec![10.0, 200.0, 30.0]),
        ("=IFERROR({10;20;30},{100;200;300;400;500})", vec![10.0, 20.0, 30.0]),
        ("=IFS({TRUE;FALSE}, {10;20;30}, TRUE, {100;200;300})", vec![10.0, 200.0]),
        (
            "=IFS({TRUE;FALSE}, 10, {TRUE;TRUE;TRUE}, {100;200;300})",
            vec![10.0, 200.0],
        ),
        ("=SWITCH({1;2},1,{10;20;30},{100;200;300})", vec![10.0, 200.0]),
        ("=SWITCH({1;2}, {1;1;1}, 10, {100;200;300})", vec![10.0, 200.0]),
    ] {
        let Value::Array(array) = evaluated(&mut page, at.clone(), formula) else {
            panic!("{formula}: lost Array")
        };
        assert_eq!((array.rows(), array.columns()), (expected.len(), 1), "{formula}");
        for (row, expected) in expected.into_iter().enumerate() {
            assert!(
                matches!(array.get(row, 0).and_then(Slot::value), Some(Value::Literal(Literal::Number(n))) if *n == expected),
                "{formula}, row {row}"
            );
        }
    }
    for formula in [
        "=IFERROR([1,2], {10,20,30;40,50,60})",
        "=IFNA([1,2], {10,20,30;40,50,60})",
        "=IFS([TRUE,FALSE], {10,20;30,40}, TRUE, 99)",
        "=SWITCH([1,2],1,{10,20;30,40},99)",
    ] {
        assert!(
            matches!(evaluated(&mut page, at.clone(), formula), Value::List(list) if list.len() == 2),
            "{formula}"
        );
    }
}

#[test]
fn r84_collection_results_spill_only_with_an_explicit_outermost_spill() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 0);
    for formula in [
        "=IF({TRUE;FALSE},1,0)",
        "=IFS({TRUE;FALSE},1,TRUE,0)",
        "=SWITCH({1;2},1,1,0)",
        "=IFERROR({#N/A;2},1)",
        "=IFNA({#N/A;2},1)",
        "=NOT({TRUE;FALSE})",
        "=ISNUMBER({1;\"x\"})",
        "=N({TRUE;\"x\"})",
    ] {
        page.apply(vec![Operation::SetFormula {
            at: at.clone(),
            text: formula.into(),
        }]);
        assert!(
            matches!(evaluated(&mut page, at.clone(), "=A1"), Value::Array(a) if (a.rows(), a.columns()) == (2, 1)),
            "{formula}"
        );
        assert!(
            matches!(evaluated(&mut page, at.clone(), "=A2"), Value::Empty),
            "{formula}"
        );
        assert_eq!(
            evaluated(&mut page, at.clone(), "=A1#").error_kind(),
            Some(ErrorKind::Ref)
        );
        page.apply(vec![Operation::SetFormula {
            at: at.clone(),
            text: format!("=SPILL({})", &formula[1..]),
        }]);
        assert!(
            !matches!(evaluated(&mut page, at.clone(), "=A2"), Value::Empty),
            "{formula}"
        );
        assert!(
            matches!(evaluated(&mut page, at.clone(), "=A1#"), Value::Array(a) if (a.rows(), a.columns()) == (2, 1))
        );
    }
    page.apply(vec![Operation::SetFormula {
        at: at.clone(),
        text: "=IF(TRUE,SPILL({1;2}),0)".into(),
    }]);
    assert!(matches!(evaluated(&mut page, at, "=A2"), Value::Empty));
}

#[test]
fn r163_empty_iterables_keep_their_kind_and_dimensions() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 1);
    for input in [List::new().into(), Array::new(0, 3).unwrap().into()] {
        let list = matches!(input, Value::List(_));
        page.apply(vec![Operation::SetValue {
            at: page.cell(block, 0, 0),
            value: input,
        }]);
        for formula in [
            "=IF(A1,{1,2;3,4},0)",
            "=IFS(A1,1,TRUE,{1,2;3,4})",
            "=SWITCH(A1,1,1,{1,2;3,4})",
            "=IFERROR(A1,{1,2;3,4})",
            "=IFNA(A1,{1,2;3,4})",
        ] {
            let result = evaluated(&mut page, at.clone(), formula);
            match result {
                Value::List(items) if list => assert!(items.is_empty(), "{formula}"),
                Value::Array(array) if !list => assert_eq!((array.rows(), array.columns()), (0, 3), "{formula}"),
                other => panic!("{formula}: changed empty iterable {other:?}"),
            }
        }
    }
}

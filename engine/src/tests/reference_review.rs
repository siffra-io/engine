//! R209/R216 review regressions: printed names and composed reference errors.
use super::formula_math::{evaluate, number};
use super::wire::Page;
use crate::*;

fn stored(p: &Page, at: &Address) -> Value {
    p.engine.document().result(at).unwrap().value
}

#[test]
fn r209_formula_text_follows_name_spelling_through_rename_undo_and_redo() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let made = p.apply(vec![Operation::AddName {
        name: "Tax".into(),
        content: Named::Value(Slot::new(Value::number(5.))),
    }]);
    let Made::Name(tax) = made.made[0] else { panic!() };
    let b = p.grid(
        "Sheet",
        &[
            (0, 0, "=Tax"),
            (0, 1, "=FORMULATEXT(A1)"),
            (0, 2, "=A1+1"),
            (0, 3, "=FORMULATEXT(C1)"),
        ],
    );
    let at = p.cell(b, 0, 1);
    let assert_text = |p: &Page, want: &str| {
        assert!(matches!(stored(p, &at), Value::Literal(Literal::Text(t)) if t.as_ref() == want));
        number(&stored(p, &p.cell(b, 0, 2)), 6.);
        assert!(matches!(stored(p, &p.cell(b, 0, 3)), Value::Literal(Literal::Text(t)) if t.as_ref() == "=A1+1"));
    };
    assert_text(&p, "=Tax");
    let change = p.apply(vec![Operation::RenameName {
        name: tax,
        to: "Levy".into(),
    }]);
    assert_text(&p, "=Levy");
    assert!(change.changed.cells.iter().any(|(_, r)| r.contains(0, 1)));
    assert!(
        change
            .changed
            .cells
            .iter()
            .all(|(_, r)| !r.contains(0, 0) && !r.contains(0, 2) && !r.contains(0, 3))
    );
    let Reply::Undo(Ok(changed)) = p.send(Request::Undo(change.record.clone())) else {
        panic!()
    };
    assert_text(&p, "=Tax");
    assert!(changed.cells.iter().any(|(_, r)| r.contains(0, 1)));
    let Reply::Redo(Ok(changed)) = p.send(Request::Redo(change.record)) else {
        panic!()
    };
    assert_text(&p, "=Levy");
    assert!(changed.cells.iter().any(|(_, r)| r.contains(0, 1)));
}

#[test]
fn r209_reference_functions_keep_computed_errors_and_their_origin_and_reason() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[(0, 0, "=1/0"), (1, 0, "2"), (0, 2, "=1/0")]);
    let at = p.cell(b, 8, 8);
    for expression in [
        "INDEX(A1:A2,3)",
        "1/0",
        "#REF!",
        "LET(x,INDEX(A1:A2,3),x)",
        "LAMBDA(x,x)(INDEX(A1:A2,3))",
        "INDEX(A1:A2,C1)",
    ] {
        p.apply(vec![Operation::SetFormula {
            at: at.clone(),
            text: format!("={expression}"),
        }]);
        let expected = stored(&p, &at);
        assert!(matches!(expected, Value::Error(_)));
        for name in ["ROW", "COLUMN", "ROWS", "COLUMNS", "AREAS", "FORMULATEXT", "TRIMRANGE"] {
            let formula = format!("={name}({expression})");
            p.apply(vec![Operation::SetFormula {
                at: at.clone(),
                text: formula.clone(),
            }]);
            let actual = stored(&p, &at);
            assert!(
                crate::same::same_value(&actual, &expected),
                "{formula}: {actual:?}, expected {expected:?}"
            );
            let Value::Error(error) = &expected else { unreachable!() };
            let Answer::CellInfo(info) = p.ask(Asked::CellInfo(at.clone())).unwrap() else {
                panic!()
            };
            let detail = info.error.unwrap();
            assert_eq!(detail.origin, error.origin);
            assert_eq!(
                detail.reason.as_ref().map(|r| (&*r.code, r.function.as_deref())),
                error.reason.as_ref().map(|r| (&*r.code, r.function.as_deref()))
            );
        }
        assert!(matches!(
            evaluate(&mut p, &at, &format!("=ISREF({expression})")),
            Value::Literal(Literal::Boolean(false))
        ));
        assert_eq!(
            evaluate(&mut p, &at, &format!("=ISFORMULA({expression})")).error_kind(),
            expected.error_kind()
        );
    }
    number(&evaluate(&mut p, &at, "=ROW(A1)"), 1.);
    number(&evaluate(&mut p, &at, "=COLUMN(A1)"), 1.);
    number(&evaluate(&mut p, &at, "=AREAS(A1)"), 1.);
    assert!(
        matches!(evaluate(&mut p, &at, "=FORMULATEXT(A1)"), Value::Literal(Literal::Text(t)) if t.as_ref() == "=1/0")
    );
    for name in ["ROW", "COLUMN", "ROWS", "COLUMNS", "AREAS", "FORMULATEXT", "TRIMRANGE"] {
        assert_eq!(
            evaluate(&mut p, &at, &format!("={name}(Missing)")).error_kind(),
            Some(ErrorKind::Name)
        );
    }
    for (column, formula) in [
        "=AREAS(A4)",
        "=ROW(B4)",
        "=COLUMN(C4)",
        "=FORMULATEXT(D4)",
        "=ISREF(TRIMRANGE(E4:E5,0,0))",
    ]
    .into_iter()
    .enumerate()
    {
        p.apply(vec![Operation::SetFormula {
            at: p.cell(b, 3, column as u32),
            text: formula.into(),
        }]);
    }
    number(&stored(&p, &p.cell(b, 3, 0)), 1.);
    number(&stored(&p, &p.cell(b, 3, 1)), 4.);
    number(&stored(&p, &p.cell(b, 3, 2)), 3.);
    assert!(
        matches!(stored(&p, &p.cell(b, 3, 3)), Value::Literal(Literal::Text(t)) if t.as_ref() == "=FORMULATEXT(D4)")
    );
    assert!(matches!(
        stored(&p, &p.cell(b, 3, 4)),
        Value::Literal(Literal::Boolean(true))
    ));
}

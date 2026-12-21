//! R209: reference shapes, strict controls, metadata and Empty edges.
use super::formula_math::{evaluate, number};
use super::wire::Page;
use crate::*;

#[test]
fn r209_row_and_column_arrays_have_their_respective_axis_orientation() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[]);
    let at = p.cell(b, 8, 8);
    for (f, shape, values) in [
        ("=ROW(B3:D5)", (3, 1), vec![3., 4., 5.]),
        ("=COLUMN(B3:D5)", (1, 3), vec![2., 3., 4.]),
    ] {
        let Value::Array(a) = evaluate(&mut p, &at, f) else {
            panic!("{f}: expected axis Array")
        };
        assert_eq!((a.rows(), a.columns()), shape);
        for (i, n) in values.into_iter().enumerate() {
            number(a.get(i / shape.1, i % shape.1).and_then(Slot::value).unwrap(), n);
        }
    }
    let key = p.engine.document_mut().keys.intern("total");
    let property = Address::block(b).then(Step::Key(key));
    for f in ["=ROW()", "=COLUMN()"] {
        let value = evaluate(&mut p, &property, f);
        let Value::Error(e) = value else { panic!("{f}") };
        assert_eq!(e.kind, ErrorKind::Value);
        assert_eq!(&*e.reason.as_ref().unwrap().code, "needs_grid_cell");
    }
    number(&evaluate(&mut p, &property, "=ROW(Sheet!B5)"), 5.);
}

#[test]
fn r209_index_positions_are_scalar_numbers_and_preserve_selected_error_metadata() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[(0, 0, "=1/0")]);
    let at = p.cell(b, 8, 8);
    for f in [
        "=INDEX({1;2},TRUE)",
        "=INDEX({1;2},\"1\")",
        "=INDEX({1;2},{1;2})",
        "=INDEX({1,2},1,[1])",
        "=INDEX({1;2},1,TRUE)",
    ] {
        assert_eq!(evaluate(&mut p, &at, f).error_kind(), Some(ErrorKind::Value), "{f}");
    }
    for f in ["=INDEX({1;2},-1)", "=INDEX({1;2},3)", "=INDEX({1,2},1,3)"] {
        assert_eq!(evaluate(&mut p, &at, f).error_kind(), Some(ErrorKind::Ref), "{f}");
    }
    number(&evaluate(&mut p, &at, "=SUM(INDEX({10;20},1.9))"), 10.);
    number(&evaluate(&mut p, &at, "=INDEX({10,20},2)"), 20.);
    let original = p.engine.document().result(&p.cell(b, 0, 0)).unwrap().value;
    let selected = evaluate(&mut p, &at, "=INDEX(A1:A2,1)");
    assert!(crate::same::same_value(&original, &selected));
    let nested = List::from_slots([Slot::new(Value::number(2.)), Slot::new(Value::number(3.))]).unwrap();
    let list = List::from_slots([Slot::new(Value::number(1.)), Slot::new(nested.into())]).unwrap();
    p.apply(vec![Operation::SetValue {
        at: p.cell(b, 1, 0),
        value: list.into(),
    }]);
    assert!(matches!(
        evaluate(&mut p, &at, "=INDEX(CHOOSE(1,A2),2)"),
        Value::List(_)
    ));
    for formula in ["=ISREF(+INDEX(A1:A2,1))", "=ISREF(INDEX(A1:A2,1)+0)"] {
        assert!(matches!(
            evaluate(&mut p, &at, formula),
            Value::Literal(Literal::Boolean(false))
        ));
    }
    p.apply(vec![Operation::SetFormula {
        at: p.cell(b, 0, 3),
        text: "=INDEX(A1:A2,1)+D1".into(),
    }]);
    assert_eq!(
        p.engine.document().result(&p.cell(b, 0, 3)).unwrap().value.error_kind(),
        Some(ErrorKind::Div0)
    );
}

#[test]
fn r209_trim_modes_keep_empty_text_and_trim_by_position() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[(1, 1, "=\"\""), (2, 2, "0")]);
    let at = p.cell(b, 8, 8);
    for (f, w) in [
        ("=ROWS(TRIMRANGE(A1:D4,0,0))", 4.),
        ("=ROWS(TRIMRANGE(A1:D4,1,0))", 3.),
        ("=ROWS(TRIMRANGE(A1:D4,2,0))", 3.),
        ("=ROWS(TRIMRANGE(A1:D4,3,0))", 2.),
        ("=COLUMNS(TRIMRANGE(A1:D4,0,1))", 3.),
        ("=COLUMNS(TRIMRANGE(A1:D4,0,2))", 3.),
        ("=COLUMNS(TRIMRANGE(A1:D4,0,3))", 2.),
    ] {
        number(&evaluate(&mut p, &at, f), w);
    }
    for f in ["=TRIMRANGE(A1:D4,4)", "=TRIMRANGE(A1:D4,TRUE)", "=TRIMRANGE({1,2})"] {
        assert_eq!(evaluate(&mut p, &at, f).error_kind(), Some(ErrorKind::Value), "{f}");
    }
    number(&evaluate(&mut p, &at, "=ROWS(TRIMRANGE(F1:F2,0,0))"), 2.);
    p.apply(vec![Operation::SetFormula {
        at: p.cell(b, 3, 6),
        text: "=ROWS(TRIMRANGE(G1:G4,0,0))".into(),
    }]);
    number(&p.engine.document().result(&p.cell(b, 3, 6)).unwrap().value, 4.);
}

#[test]
fn r209_address_modes_and_boolean_switch_remain_typed() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[]);
    let at = p.cell(b, 8, 8);
    for (f, w) in [
        ("=ADDRESS(3,2,1)", "$B$3"),
        ("=ADDRESS(3,2,2)", "B$3"),
        ("=ADDRESS(3,2,3)", "$B3"),
        ("=ADDRESS(3,2,4)", "B3"),
    ] {
        assert!(matches!(evaluate(&mut p,&at,f),Value::Literal(Literal::Text(t)) if &*t==w));
    }
    for f in [
        "=ADDRESS(0,1)",
        "=ADDRESS(1,0)",
        "=ADDRESS(1,1,5)",
        "=ADDRESS(1,1,1,1)",
        "=ADDRESS([1],1)",
        "=ADDRESS(1,1,1,TRUE,3)",
    ] {
        assert_eq!(evaluate(&mut p, &at, f).error_kind(), Some(ErrorKind::Value), "{f}");
    }
}

#[test]
fn r209_let_and_lambda_keep_references_until_their_consumer_reads_them() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[(0, 0, "2"), (1, 0, "3"), (2, 0, "5")]);
    let at = p.cell(b, 8, 8);
    for f in [
        "=LET(x,A1,ISREF(x))",
        "=ISREF(LET(x,A1,x))",
        "=LAMBDA(x,ISREF(x))(A1)",
        "=ISREF(LAMBDA(x,x)(A1:A3))",
        "=LET(x,INDEX(A1:A3,2),ISFORMULA(x))=FALSE",
        "=LET(f,IF,ISREF(f(TRUE,A1,A2)))",
    ] {
        assert!(
            matches!(evaluate(&mut p, &at, f), Value::Literal(Literal::Boolean(true))),
            "{f}"
        );
    }
    number(&evaluate(&mut p, &at, "=LET(x,A1:A3,SUM(x))"), 10.);
    number(&evaluate(&mut p, &at, "=LAMBDA(x,SUM(x))(A1:A3)"), 10.);
    p.apply(vec![Operation::SetFormula {
        at: p.cell(b, 0, 3),
        text: "=LET(x,D1,ISREF(x))".into(),
    }]);
    assert!(matches!(
        p.engine.document().result(&p.cell(b, 0, 3)).unwrap().value,
        Value::Literal(Literal::Boolean(true))
    ));
    p.apply(vec![Operation::SetFormula {
        at: p.cell(b, 1, 3),
        text: "=LAMBDA(x,ISREF(x))(D2)".into(),
    }]);
    assert!(matches!(
        p.engine.document().result(&p.cell(b, 1, 3)).unwrap().value,
        Value::Literal(Literal::Boolean(true))
    ));
}

#[test]
fn r216_formula_text_maps_reference_geometry_without_value_cycles() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[(0, 0, "=FORMULATEXT(A1:B2)"), (1, 1, "=1+2")]);
    let value = p.engine.document().result(&p.cell(b, 0, 0)).unwrap().value;
    let Value::Array(a) = value else {
        panic!("expected contained formula-text Array")
    };
    assert_eq!((a.rows(), a.columns()), (2, 2));
    assert!(
        matches!(a.get(0,0).and_then(Slot::value),Some(Value::Literal(Literal::Text(t))) if &**t=="=FORMULATEXT(A1:B2)")
    );
    assert!(matches!(a.get(1,1).and_then(Slot::value),Some(Value::Literal(Literal::Text(t))) if &**t=="=1+2"));
    assert_eq!(
        a.get(0, 1).and_then(Slot::value).unwrap().error_kind(),
        Some(ErrorKind::NotAvailable)
    );
    let change = p.apply(vec![Operation::SetFormula {
        at: p.cell(b, 1, 1),
        text: "=SUM(4,5)".into(),
    }]);
    let Value::Array(a) = p.engine.document().result(&p.cell(b, 0, 0)).unwrap().value else {
        panic!()
    };
    assert!(matches!(a.get(1,1).and_then(Slot::value),Some(Value::Literal(Literal::Text(t))) if &**t=="=SUM(4, 5)"));
    p.send(Request::Undo(change.record));
    let Value::Array(a) = p.engine.document().result(&p.cell(b, 0, 0)).unwrap().value else {
        panic!()
    };
    assert!(matches!(a.get(1,1).and_then(Slot::value),Some(Value::Literal(Literal::Text(t))) if &**t=="=1+2"));
}

#[test]
fn r216_formula_text_over_a_huge_range_answers_promptly() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[(5, 0, "=1+2")]);
    let at = p.cell(b, 0, 200);
    let start = std::time::Instant::now();
    let whole = p.ask(Asked::Evaluate {
        at: at.clone(),
        text: "=FORMULATEXT(A:C)".into(),
        overrides: Vec::new(),
    });
    assert!(matches!(whole, Err(EngineError::OutOfRange)), "{whole:?}");
    super::timing::within(start, 100, "A:C");
    let start = std::time::Instant::now();
    let Value::Array(a) = evaluate(&mut p, &at, "=FORMULATEXT(A1:CV2000)") else {
        panic!("expected an Array")
    };
    // 200,000 cells: about 0.2 s in a release build.
    super::timing::within(start, 1000, "A1:CV2000");
    assert_eq!((a.rows(), a.columns()), (2000, 100));
    assert!(matches!(a.get(5,0).and_then(Slot::value),Some(Value::Literal(Literal::Text(t))) if &**t=="=1+2"));
    assert_eq!(
        a.get(9, 9).and_then(Slot::value).unwrap().error_kind(),
        Some(ErrorKind::NotAvailable)
    );
}

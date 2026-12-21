//! R209: captured references remain transient and keep exact dependencies.
use super::formula_math::{evaluate, number};
use super::wire::Page;
use crate::*;

#[test]
fn r209_named_lambda_factories_keep_captured_references_and_follow_edits_and_undo() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[(0, 0, "1"), (0, 2, "10"), (1, 2, "20"), (2, 2, "30")]);
    let made = p.apply(vec![Operation::AddName {
        name: "MakePicker".into(),
        content: Named::Value(Slot::new(Value::Empty)),
    }]);
    let Made::Name(id) = made.made[0] else { panic!() };
    let name = Address::name(id);
    p.apply(vec![Operation::SetFormula {
        at: name.clone(),
        text: "=LAMBDA(data,LAMBDA(n,SUM(data)+n))".into(),
    }]);
    p.apply(vec![Operation::SetFormula {
        at: p.cell(b, 0, 1),
        text: "=LET(pick,MakePicker(C1:C3),pick(A1))".into(),
    }]);
    number(&p.engine.document().result(&p.cell(b, 0, 1)).unwrap().value, 61.);
    assert!(!p.engine.document().calc.dynamic.contains(&p.cell(b, 0, 1)));
    let changed = p.apply(vec![Operation::SetFormula {
        at: name.clone(),
        text: "=LAMBDA(data,LAMBDA(n,INDEX(data,n)))".into(),
    }]);
    number(&p.engine.document().result(&p.cell(b, 0, 1)).unwrap().value, 10.);
    assert!(p.engine.document().calc.dynamic.contains(&p.cell(b, 0, 1)));
    p.send(Request::Undo(changed.record));
    number(&p.engine.document().result(&p.cell(b, 0, 1)).unwrap().value, 61.);
    assert!(!p.engine.document().calc.dynamic.contains(&p.cell(b, 0, 1)));
    p.apply(vec![Operation::SetFormula {
        at: name.clone(),
        text: "=LAMBDA(data,LAMBDA(n,INDEX(data,n)))".into(),
    }]);
    p.apply(vec![Operation::SetValue {
        at: p.cell(b, 0, 0),
        value: Value::number(3.),
    }]);
    number(&p.engine.document().result(&p.cell(b, 0, 1)).unwrap().value, 30.);
    let changed = p.apply(vec![Operation::SetFormula {
        at: name.clone(),
        text: "=LAMBDA(data,LAMBDA(n,SUM(data)+n))".into(),
    }]);
    number(&p.engine.document().result(&p.cell(b, 0, 1)).unwrap().value, 63.);
    assert!(!p.engine.document().calc.dynamic.contains(&p.cell(b, 0, 1)));
    p.send(Request::Undo(changed.record));
    number(&p.engine.document().result(&p.cell(b, 0, 1)).unwrap().value, 30.);
    assert!(p.engine.document().calc.dynamic.contains(&p.cell(b, 0, 1)));
    let changed = p.apply(vec![Operation::SetValue {
        at: p.cell(b, 2, 2),
        value: Value::number(35.),
    }]);
    number(&p.engine.document().result(&p.cell(b, 0, 1)).unwrap().value, 35.);
    p.send(Request::Undo(changed.record));
    number(&p.engine.document().result(&p.cell(b, 0, 1)).unwrap().value, 30.);
    let change = p.apply(vec![Operation::SetFormula {
        at: name,
        text: "=LAMBDA(data,LAMBDA(n,INDEX(data,4-n)))".into(),
    }]);
    number(&p.engine.document().result(&p.cell(b, 0, 1)).unwrap().value, 10.);
    p.send(Request::Undo(change.record));
    number(&p.engine.document().result(&p.cell(b, 0, 1)).unwrap().value, 30.);
    let at = p.cell(b, 8, 8);
    assert_eq!(
        evaluate(&mut p, &at, "=MakePicker(C1:C3)").error_kind(),
        Some(ErrorKind::Calc)
    );
    assert!(matches!(
        evaluate(&mut p, &at, "=LET(pick,MakePicker(C1:C3),ISREF(pick(2)))"),
        Value::Literal(Literal::Boolean(true))
    ));
}

#[test]
fn r209_computed_named_container_shapes_recalculate_before_reference_selection() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[(0, 0, "2")]);
    let made = p.apply(vec![Operation::AddName {
        name: "Months".into(),
        content: Named::Value(Slot::new(Value::Empty)),
    }]);
    let Made::Name(id) = made.made[0] else { panic!() };
    p.apply(vec![Operation::SetFormula {
        at: Address::name(id),
        text: "=SEQUENCE(Sheet!A1)".into(),
    }]);
    p.apply(vec![
        Operation::SetFormula {
            at: p.cell(b, 0, 1),
            text: "=ROWS(Months)".into(),
        },
        Operation::SetFormula {
            at: p.cell(b, 1, 1),
            text: "=INDEX(Months,A1)".into(),
        },
    ]);
    number(&p.engine.document().result(&p.cell(b, 0, 1)).unwrap().value, 2.);
    number(&p.engine.document().result(&p.cell(b, 1, 1)).unwrap().value, 2.);
    let change = p.apply(vec![Operation::SetValue {
        at: p.cell(b, 0, 0),
        value: Value::number(4.),
    }]);
    number(&p.engine.document().result(&p.cell(b, 0, 1)).unwrap().value, 4.);
    number(&p.engine.document().result(&p.cell(b, 1, 1)).unwrap().value, 4.);
    p.send(Request::Undo(change.record));
    number(&p.engine.document().result(&p.cell(b, 0, 1)).unwrap().value, 2.);
    number(&p.engine.document().result(&p.cell(b, 1, 1)).unwrap().value, 2.);
}

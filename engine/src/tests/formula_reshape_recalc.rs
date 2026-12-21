//! R73/R84/R89: reshape keeps values whole and recalculates through edits and history.
use super::formula_math::{evaluate, number};
use super::wire::Page;
use crate::*;

#[test]
fn r73_reshape_preserves_nested_values_and_error_provenance() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[(0, 7, "=NOT(1)")]);
    let at = p.cell(b, 0, 9);
    let original = evaluate(&mut p, &at, "=H1");
    let mut object = Object::new();
    object.set("id", Slot::new(Value::number(17.0))).unwrap();
    let input = List::from_slots(
        [Value::Empty, object.into(), original.clone(), Value::number(5.0)]
            .into_iter()
            .map(Slot::new),
    )
    .unwrap();
    p.apply(vec![Operation::SetValue {
        at: p.cell(b, 0, 0),
        value: input.into(),
    }]);
    for (formula, obj_at, err_at) in [
        ("=SORT(A1)", (2, 0), (1, 0)),
        ("=SORT(A1,1,-1)", (0, 0), (1, 0)),
        ("=SORTBY(A1,[4,3,2,1])", (2, 0), (1, 0)),
        ("=UNIQUE(A1)", (1, 0), (2, 0)),
        ("=CHOOSEROWS(A1,-3,-2)", (0, 0), (1, 0)),
        ("=CHOOSECOLS(A1,1)", (1, 0), (2, 0)),
        ("=HSTACK(A1,[9])", (1, 0), (2, 0)),
        ("=VSTACK(A1,[9])", (1, 0), (2, 0)),
        ("=TOCOL(A1,1)", (0, 0), (1, 0)),
        ("=TOROW(A1)", (0, 1), (0, 2)),
        ("=WRAPROWS(A1,2)", (0, 1), (1, 0)),
        ("=WRAPCOLS(A1,2)", (1, 0), (0, 1)),
        ("=EXPAND(A1,5,2)", (1, 0), (2, 0)),
    ] {
        let result = evaluate(&mut p, &at, formula);
        let Value::Object(object) = crate::ops::item(&result, obj_at.0, obj_at.1) else {
            panic!("{formula}");
        };
        number(object.get("id").and_then(Slot::value).unwrap(), 17.0);
        let Value::Error(error) = crate::ops::item(&result, err_at.0, err_at.1) else {
            panic!("{formula}");
        };
        let Value::Error(original) = &original else {
            panic!("source error");
        };
        assert_eq!(
            (error.kind, &error.origin, &error.reason),
            (original.kind, &original.origin, &original.reason),
            "{formula}"
        );
    }
    assert!(crate::ops::item(&evaluate(&mut p, &at, "=SORT(A1,1,-1)"), 3, 0).is_empty());
}

#[test]
fn r84_reshape_composition_only_spills_explicitly_and_refreshes_on_undo() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid(
        "Sheet",
        &[
            (0, 0, "3"),
            (1, 0, "1"),
            (2, 0, "3"),
            (3, 0, "2"),
            (0, 2, "=SORT(UNIQUE(A1:A4))"),
            (0, 4, "=SPILL(C1)"),
        ],
    );
    let at = p.cell(b, 0, 9);
    assert!(evaluate(&mut p, &at, "=C2").is_empty());
    number(&evaluate(&mut p, &at, "=E3"), 3.0);
    let change = p.apply(vec![Operation::SetValue {
        at: p.cell(b, 3, 0),
        value: Value::number(1.0),
    }]);
    number(&evaluate(&mut p, &at, "=E2"), 3.0);
    assert!(evaluate(&mut p, &at, "=E3").is_empty());
    assert!(matches!(
        p.send(Request::Undo(change.record.clone())),
        Reply::Undo(Ok(_))
    ));
    number(&evaluate(&mut p, &at, "=E3"), 3.0);
    assert!(matches!(p.send(Request::Redo(change.record)), Reply::Redo(Ok(_))));
    assert!(evaluate(&mut p, &at, "=E3").is_empty());
}

#[test]
fn r90_reshape_checks_rectangular_limits_before_traversing_or_padding() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[]);
    let at = p.cell(b, 0, 9);
    for formula in ["=UNIQUE(A1:B1048576)", "=EXPAND({1,2},1048576,2,1)"] {
        assert!(
            matches!(
                p.ask(Asked::Evaluate {
                    at: at.clone(),
                    text: formula.into(),
                    overrides: Vec::new()
                }),
                Err(EngineError::OutOfRange)
            ),
            "{formula}"
        );
    }
}

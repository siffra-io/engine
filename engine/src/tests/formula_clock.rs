//! R207: typed wall-clock/random functions through the production byte entry.
use super::formula_math::{evaluate, number};
use super::wire::Page;
use crate::*;

pub(super) fn context(seed: u64) -> RecalcContext {
    RecalcContext {
        utc_millis: 1_763_078_399_999.0,
        offset_minutes: 60,
        seed,
    }
}

pub(super) fn contextual(page: &mut Page, request: Request, context: RecalcContext) -> Reply {
    page.send(Request::WithContext {
        context,
        request: Box::new(request),
    })
}

pub(super) fn value(page: &Page, at: &Address) -> Value {
    page.engine.document().result(at).unwrap().value
}

pub(super) fn numeric(value: &Value) -> f64 {
    match value {
        Value::Literal(Literal::Number(number)) => *number,
        other => panic!("wanted Number, got {other:?}"),
    }
}

#[test]
fn r207_clock_requires_inputs_then_freezes_local_wall_time_without_serial_conversion() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let block = p.grid("Sheet", &[(0, 0, "=NOW()"), (0, 1, "=TODAY()"), (0, 2, "=RAND()")]);
    let at = p.cell(block, 0, 0);
    let missing = value(&p, &at);
    assert_eq!(missing.error_kind(), Some(ErrorKind::Num));
    let Value::Error(error) = missing else { panic!() };
    assert_eq!(
        error.reason.as_ref().unwrap().code.as_ref(),
        "missing_recalculation_context"
    );
    let supplied = RecalcContext {
        utc_millis: -1.0,
        offset_minutes: 60,
        seed: 19,
    };
    contextual(&mut p, Request::RecalcVolatile, supplied);
    assert!(matches!(value(&p, &at), Value::Literal(Literal::DateTime(3_599_999.0))));
    assert!(matches!(
        value(&p, &p.cell(block, 0, 1)),
        Value::Literal(Literal::Date(0.0))
    ));
    // Old valid commands retain the previously supplied inputs.
    p.send(Request::RecalcVolatile);
    assert!(matches!(value(&p, &at), Value::Literal(Literal::DateTime(3_599_999.0))));
    let west = RecalcContext {
        utc_millis: 0.0,
        offset_minutes: -60,
        seed: 19,
    };
    contextual(&mut p, Request::RecalcVolatile, west);
    assert!(matches!(
        value(&p, &p.cell(block, 0, 1)),
        Value::Literal(Literal::Date(-1.0))
    ));
    number(&evaluate(&mut p, &at, "=TYPE(NOW())"), 103.0);
    number(&evaluate(&mut p, &at, "=TYPE(TODAY())"), 101.0);
}

#[test]
fn r207_random_calls_cells_and_lambda_invocations_have_distinct_repeatable_streams() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let block = p.grid(
        "Sheet",
        &[
            (0, 0, "=RAND()"),
            (0, 1, "=RAND()"),
            (0, 2, "=LET(a,RAND(),b,RAND(),VSTACK(a,b))"),
            (0, 3, "=MAP(SEQUENCE(6),LAMBDA(x,RAND()))"),
        ],
    );
    contextual(&mut p, Request::RecalcVolatile, context(9));
    let first: Vec<_> = (0..4).map(|col| value(&p, &p.cell(block, 0, col))).collect();
    let a = numeric(&first[0]);
    let b = numeric(&first[1]);
    assert!((0.0..1.0).contains(&a) && (0.0..1.0).contains(&b));
    assert_ne!(a, b);
    let Value::Array(pair) = &first[2] else { panic!() };
    assert_ne!(
        numeric(pair.get(0, 0).unwrap().value().unwrap()),
        numeric(pair.get(1, 0).unwrap().value().unwrap())
    );
    let Value::Array(array) = &first[3] else { panic!() };
    let mapped: Vec<_> = (0..6)
        .map(|row| numeric(array.get(row, 0).unwrap().value().unwrap()))
        .collect();
    assert!(mapped.windows(2).all(|pair| pair[0] != pair[1]));
    contextual(&mut p, Request::RecalcVolatile, context(9));
    for (col, expected) in first.iter().enumerate() {
        assert!(crate::same::same_value(
            expected,
            &value(&p, &p.cell(block, 0, col as u32))
        ));
    }
    let at = p.cell(block, 0, 0);
    // Pure formula questions don't advance the document's stream or time.
    number(&evaluate(&mut p, &at, "=RAND()"), a);
    number(&evaluate(&mut p, &at, "=RAND()"), a);
    contextual(&mut p, Request::RecalcVolatile, context(10));
    assert_ne!(numeric(&value(&p, &at)), a);
}

#[test]
fn r207_random_bounds_keep_capture_rounding_strong_types_and_existing_error_origins() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let block = p.grid("Sheet", &[(0, 0, "=1/0")]);
    contextual(&mut p, Request::RecalcVolatile, context(12));
    let at = p.cell(block, 0, 8);
    for (formula, expected) in [
        ("=RANDBETWEEN(1.2,1.8)", 2.0),
        ("=RANDBETWEEN(-1.8,-1.2)", -1.0),
        ("=RANDBETWEEN(-2.8,-1.2)", -2.0),
        ("=RANDBETWEEN(0,0)", 0.0),
        ("=RANDBETWEEN(1e100,1e100)", 1e100),
        (
            "=RANDBETWEEN(9007199254740994,9007199254740994)",
            9_007_199_254_740_994.0,
        ),
    ] {
        number(&evaluate(&mut p, &at, formula), expected);
    }
    for formula in [
        "=RANDBETWEEN(TRUE,2)",
        "=RANDBETWEEN(1,FALSE)",
        "=RANDBETWEEN(\"1\",2)",
        "=RANDBETWEEN(1,[2])",
    ] {
        assert_eq!(
            evaluate(&mut p, &at, formula).error_kind(),
            Some(ErrorKind::Value),
            "{formula}"
        );
    }
    assert_eq!(
        evaluate(&mut p, &at, "=RANDBETWEEN(2,1)").error_kind(),
        Some(ErrorKind::Num)
    );
    let expected = value(&p, &p.cell(block, 0, 0));
    let actual = evaluate(&mut p, &at, "=RANDBETWEEN(A1,2)");
    assert!(crate::same::same_value(&expected, &actual));
    let input: Value = List::from_slots([
        Slot::new(Value::number(2.0)),
        Slot::new(Value::text("no")),
        Slot::new(List::new().into()),
        Slot::new(Value::number(3.0)),
    ])
    .unwrap()
    .into();
    p.apply(vec![Operation::SetValue {
        at: p.cell(block, 0, 1),
        value: input,
    }]);
    let Value::List(answer) = evaluate(&mut p, &at, "=RANDBETWEEN(B1,3)") else {
        panic!()
    };
    assert_eq!(answer.len(), 4);
    assert_eq!(
        answer.get(1).unwrap().value().unwrap().error_kind(),
        Some(ErrorKind::Value)
    );
    assert_eq!(
        answer.get(2).unwrap().value().unwrap().error_kind(),
        Some(ErrorKind::Value)
    );
    number(answer.get(3).unwrap().value().unwrap(), 3.0);
}

#[test]
fn r207_randarray_is_contained_bounded_and_requires_typed_scalar_controls() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let block = p.grid("Sheet", &[(0, 0, "=RANDARRAY(3,2,-5,5,TRUE)")]);
    contextual(&mut p, Request::RecalcVolatile, context(12));
    let at = p.cell(block, 0, 0);
    let Value::Array(array) = value(&p, &at) else { panic!() };
    assert_eq!((array.rows(), array.columns()), (3, 2));
    for (_, slot) in array.filled_cells() {
        let n = numeric(slot.value().unwrap());
        assert!((-5.0..=5.0).contains(&n) && n.fract() == 0.0);
    }
    assert!(matches!(value(&p, &p.cell(block, 0, 1)), Value::Empty));
    for formula in [
        "=RANDARRAY(TRUE)",
        "=RANDARRAY([2])",
        "=RANDARRAY(1,1,0,1,1)",
        "=RANDARRAY(1,1,0,1,\"TRUE\")",
        "=RANDARRAY(1,1,1.2,2.8,TRUE)",
        "=RANDARRAY(2,2,2,2)",
        "=RANDARRAY(-1)",
        "=RANDARRAY(-1.5)",
    ] {
        assert_eq!(
            evaluate(&mut p, &at, formula).error_kind(),
            Some(ErrorKind::Value),
            "{formula}"
        );
    }
    // Counts are whole before their sign is checked: -0.5 is 0, like 0.5.
    for formula in [
        "=RANDARRAY(0)",
        "=RANDARRAY(0.5)",
        "=RANDARRAY(-0.5)",
        "=RANDARRAY(2,-0.9)",
    ] {
        assert_eq!(
            evaluate(&mut p, &at, formula).error_kind(),
            Some(ErrorKind::Calc),
            "{formula}"
        );
    }
    assert_eq!(
        evaluate(&mut p, &at, "=RANDARRAY(1,1,#N/A,1)").error_kind(),
        Some(ErrorKind::NotAvailable)
    );
    let Value::Array(near) = evaluate(&mut p, &at, "=RANDARRAY(2,2,0,4.9406564584124654e-324)") else {
        panic!()
    };
    assert!(
        near.filled_cells()
            .all(|(_, slot)| numeric(slot.value().unwrap()) == 0.0)
    );
    let Value::Array(wide) = evaluate(&mut p, &at, "=RANDARRAY(2,3,-1e308,1e308)") else {
        panic!()
    };
    assert!(
        wide.filled_cells()
            .all(|(_, slot)| numeric(slot.value().unwrap()).is_finite())
    );
}

#[test]
fn r207_a_named_lambda_calling_rand_refreshes_on_recalc_volatile() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let made = p.apply(vec![Operation::AddName {
        name: "Roll".into(),
        content: crate::names::Named::Value(Slot::new(Value::Empty)),
    }]);
    let Made::Name(id) = made.made[0] else {
        panic!("made {:?}", made.made)
    };
    p.apply(vec![Operation::SetFormula {
        at: Address::name(id),
        text: "=LAMBDA(n,n+RAND())".into(),
    }]);
    let block = p.grid("Sheet", &[(0, 0, "=Roll(10)")]);
    let at = p.cell(block, 0, 0);
    contextual(&mut p, Request::RecalcVolatile, context(9));
    let first = numeric(&value(&p, &at));
    assert!((10.0..11.0).contains(&first), "{first}");
    contextual(&mut p, Request::RecalcVolatile, context(9));
    assert_eq!(numeric(&value(&p, &at)), first);
    contextual(&mut p, Request::RecalcVolatile, context(10));
    let next = numeric(&value(&p, &at));
    assert!((10.0..11.0).contains(&next) && next != first, "{first} {next}");
}

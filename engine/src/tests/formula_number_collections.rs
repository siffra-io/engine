//! R174/F1/F2/R84: all batch members respect typed collection boundaries.
use super::formula_math::{evaluate, number};
use super::wire::Page;
use crate::*;

const NUMERIC: &[&str] = &[
    "SIN",
    "COS",
    "TAN",
    "ASIN",
    "ACOS",
    "ATAN",
    "SINH",
    "COSH",
    "TANH",
    "ASINH",
    "ACOSH",
    "ATANH",
    "COT",
    "COTH",
    "ACOT",
    "ACOTH",
    "CSC",
    "CSCH",
    "SEC",
    "SECH",
    "DEGREES",
    "RADIANS",
    "SQRTPI",
    "FACT",
    "FACTDOUBLE",
    "ROMAN",
];

#[test]
fn r174_all_transform_names_preserve_empty_singleton_and_rectangular_inputs() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let b = page.grid("Sheet", &[]);
    let at = page.cell(b, 0, 8);
    let mut calls: Vec<String> = NUMERIC.iter().map(|name| format!("{name}(A1)")).collect();
    calls.extend(
        [
            "ATAN2(A1,1)",
            "COMBIN(A1,1)",
            "COMBINA(A1,1)",
            "PERMUT(A1,1)",
            "PERMUTATIONA(A1,1)",
            "BASE(A1,2)",
        ]
        .map(str::to_owned),
    );
    for input in [
        List::new().into(),
        List::from_slots([Slot::new(Value::number(1.0))]).unwrap().into(),
        Array::from_rows(vec![vec![Slot::new(Value::number(1.0)); 2]; 2])
            .unwrap()
            .into(),
    ] {
        let list = matches!(input, Value::List(_));
        page.apply(vec![Operation::SetValue {
            at: page.cell(b, 0, 0),
            value: input.clone(),
        }]);
        for call in &calls {
            let result = evaluate(&mut page, &at, &format!("={call}"));
            match (&input, result) {
                (Value::List(a), Value::List(v)) if list => assert_eq!(v.len(), a.len(), "{call}"),
                (Value::Array(a), Value::Array(v)) => {
                    assert_eq!((v.rows(), v.columns()), (a.rows(), a.columns()), "{call}")
                }
                (_, result) => panic!("{call}: {result:?}"),
            }
        }
    }
    for text in ["=ARABIC([\"I\",\"IV\"])", "=DECIMAL([\"1\",\"10\"],2)"] {
        assert!(matches!(evaluate(&mut page,&at,text),Value::List(v)if v.len()==2));
    }
}

#[test]
fn r174_numeric_inputs_and_secondary_controls_never_convert_other_kinds() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let b = page.grid("Sheet", &[]);
    let at = page.cell(b, 0, 8);
    for input in [
        Value::text("1"),
        Value::boolean(true),
        Value::Literal(Literal::Date(1.0)),
        Value::Literal(Literal::Time(1.0)),
        Value::Literal(Literal::DateTime(1.0)),
        Value::Literal(Literal::Duration(1.0)),
        Object::new().into(),
        Table::new(&["x"]).unwrap().into(),
    ] {
        page.apply(vec![Operation::SetValue {
            at: page.cell(b, 0, 0),
            value: input,
        }]);
        for name in NUMERIC {
            assert_eq!(
                evaluate(&mut page, &at, &format!("={name}(A1)")).error_kind(),
                Some(ErrorKind::Value),
                "{name}"
            );
        }
    }
    for text in [
        "=ATAN2(1,[1,2])",
        "=COMBIN(3,[1,2])",
        "=COMBINA(3,[1,2])",
        "=PERMUT(3,[1,2])",
        "=PERMUTATIONA(3,[1,2])",
        "=BASE(3,[2,16])",
        "=BASE(3,2,[1,2])",
        "=DECIMAL(\"10\",[2,16])",
        "=ROMAN(3,[0,1])",
    ] {
        assert_eq!(
            evaluate(&mut page, &at, text).error_kind(),
            Some(ErrorKind::Value),
            "{text}"
        );
    }
}

#[test]
fn r174_f64_domains_keep_finite_results_without_excel_cutoffs_or_factorial_overflow() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let b = page.grid("Sheet", &[]);
    let at = page.cell(b, 0, 8);
    for (text, n) in [
        ("=ASINH(1e-300)", 1e-300),
        ("=SECH(745.5)", f64::from_bits(1)),
        ("=FACTDOUBLE(-1)", 1.0),
        ("=COMBIN(1e300,0)", 1.0),
        ("=COMBINA(2,1e300)", 1e300),
        ("=PERMUTATIONA(1,1e300)", 1.0),
        ("=MULTINOMIAL(10000)", 1.0),
    ] {
        number(&evaluate(&mut page, &at, text), n);
    }
    for text in [
        "=SIN(1e100)",
        "=ACOSH(1e300)",
        "=SQRTPI(9e307)",
        "=MULTINOMIAL(170,170)",
    ] {
        assert!(
            matches!(evaluate(&mut page,&at,text),Value::Literal(Literal::Number(n))if n.is_finite()&&n!=0.0),
            "{text}"
        );
    }
    for text in [
        "=FACT(1e300)",
        "=COMBIN(1e308,2)",
        "=PERMUT(1e308,2)",
        "=MULTINOMIAL(1000,1000)",
    ] {
        assert_eq!(
            evaluate(&mut page, &at, text).error_kind(),
            Some(ErrorKind::Num),
            "{text}"
        );
    }
}

#[test]
fn r174_roman_forms_round_trip_the_whole_supported_integer_domain() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let b = page.grid("Sheet", &[]);
    let at = page.cell(b, 0, 8);
    let values = List::from_slots((0..4000).map(|n| Slot::new(Value::number(n as f64)))).unwrap();
    page.apply(vec![Operation::SetValue {
        at: page.cell(b, 0, 0),
        value: values.into(),
    }]);
    for form in 0..=4 {
        let Value::List(result) = evaluate(&mut page, &at, &format!("=ARABIC(ROMAN(A1,{form}))")) else {
            panic!("List")
        };
        assert_eq!(result.len(), 4000);
        for n in 0..4000 {
            number(result.get(n).and_then(Slot::value).unwrap(), n as f64);
        }
    }
}

#[test]
fn r89_reducers_reject_nested_items_and_keep_the_first_source_error() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let b = page.grid("Sheet", &[(0, 1, "=1/0")]);
    let at = page.cell(b, 0, 8);
    let error = evaluate(&mut page, &at, "=B1");
    let input = List::from_slots([Slot::new(Value::number(6.0)), Slot::new(error.clone())]).unwrap();
    page.apply(vec![Operation::SetValue {
        at: page.cell(b, 0, 0),
        value: input.into(),
    }]);
    for name in ["GCD", "LCM", "MULTINOMIAL"] {
        assert!(crate::same::same_value(
            &evaluate(&mut page, &at, &format!("={name}(A1)")),
            &error
        ));
    }
    let input = List::from_slots([Slot::new(Value::number(6.0)), Slot::new(List::new().into())]).unwrap();
    page.apply(vec![Operation::SetValue {
        at: page.cell(b, 0, 0),
        value: input.into(),
    }]);
    for name in ["GCD", "LCM", "MULTINOMIAL"] {
        assert_eq!(
            evaluate(&mut page, &at, &format!("={name}(A1)")).error_kind(),
            Some(ErrorKind::Value)
        );
    }
}

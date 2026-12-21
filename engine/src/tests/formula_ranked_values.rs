//! R89: collection shapes, strict data and source diagnostics.
use super::formula_math::evaluate;
use super::wire::Page;
use crate::*;

#[test]
fn queries_preserve_kind_size_and_nested_error_positions() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[]);
    let at = p.cell(b, 0, 8);
    let calls = [
        "RANK.EQ(A1,[1,2,3,4])",
        "RANK.AVG(A1,[1,2,3,4])",
        "PERCENTRANK.INC([1,2,3,4],A1)",
        "PERCENTRANK.EXC([1,2,3,4],A1)",
        "STANDARDIZE(A1,0,1)",
        "FORECAST.LINEAR(A1,[3,5,7],[1,2,3])",
    ];
    for input in [
        Value::from(List::new()),
        List::from_slots([Slot::new(Value::number(2.0))]).unwrap().into(),
        Array::from_rows(vec![vec![Slot::new(Value::number(2.0)); 2]; 2])
            .unwrap()
            .into(),
    ] {
        p.apply(vec![Operation::SetValue {
            at: p.cell(b, 0, 0),
            value: input.clone(),
        }]);
        for call in calls {
            match (&input, evaluate(&mut p, &at, &format!("={call}"))) {
                (Value::List(a), Value::List(v)) => assert_eq!(a.len(), v.len(), "{call}"),
                (Value::Array(a), Value::Array(v)) => {
                    assert_eq!((a.rows(), a.columns()), (v.rows(), v.columns()), "{call}")
                }
                (_, result) => panic!("{call}: {result:?}"),
            }
        }
    }
    p.apply(vec![Operation::SetValue {
        at: p.cell(b, 0, 0),
        value: List::from_slots([Slot::new(Value::number(2.0)), Slot::new(Object::new().into())])
            .unwrap()
            .into(),
    }]);
    for call in calls {
        let Value::List(result) = evaluate(&mut p, &at, &format!("={call}")) else {
            panic!("List")
        };
        assert!(matches!(
            result.get(0).and_then(Slot::value),
            Some(Value::Literal(Literal::Number(_)))
        ));
        assert_eq!(
            result.get(1).and_then(Slot::value).unwrap().error_kind(),
            Some(ErrorKind::Value)
        );
        if call.starts_with("PERCENTRANK") {
            let Value::Error(error) = result.get(1).and_then(Slot::value).unwrap() else {
                panic!("Error")
            };
            assert_eq!(error.reason.as_ref().unwrap().argument, 2);
        }
    }
}

#[test]
fn data_reject_non_numbers_and_settings_never_iterate() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[]);
    let at = p.cell(b, 0, 8);
    let data_calls = [
        "KURT(A1)",
        "SKEW(A1)",
        "SKEW.P(A1)",
        "MODE.SNGL(A1)",
        "MODE.MULT(A1)",
        "RANK.EQ(1,A1)",
        "RANK.AVG(1,A1)",
        "PERCENTILE.INC(A1,0.5)",
        "PERCENTILE.EXC(A1,0.5)",
        "QUARTILE.INC(A1,2)",
        "QUARTILE.EXC(A1,2)",
        "PERCENTRANK.INC(A1,1)",
        "PERCENTRANK.EXC(A1,1)",
        "CORREL(A1,[1,2,3])",
        "PEARSON(A1,[1,2,3])",
        "RSQ(A1,[1,2,3])",
        "SLOPE(A1,[1,2,3])",
        "INTERCEPT(A1,[1,2,3])",
        "STEYX(A1,[1,2,3])",
        "COVARIANCE.P(A1,[1,2,3])",
        "COVARIANCE.S(A1,[1,2,3])",
        "FORECAST.LINEAR(1,A1,[1,2,3])",
    ];
    for invalid in [
        Value::text("2"),
        Value::boolean(true),
        Value::Literal(Literal::Date(1.0)),
        Value::Literal(Literal::Time(1.0)),
        Value::Literal(Literal::DateTime(1.0)),
        Value::Literal(Literal::Duration(1.0)),
        List::new().into(),
        Object::new().into(),
        Table::new(&["x"]).unwrap().into(),
    ] {
        let data = List::from_slots(
            [Value::number(1.0), invalid, Value::number(3.0)]
                .into_iter()
                .map(Slot::new),
        )
        .unwrap();
        p.apply(vec![Operation::SetValue {
            at: p.cell(b, 0, 0),
            value: data.into(),
        }]);
        for call in data_calls {
            assert_eq!(
                evaluate(&mut p, &at, &format!("={call}")).error_kind(),
                Some(ErrorKind::Value),
                "{call}"
            );
        }
    }
    for text in [
        "=RANK.EQ(1,[1,2,3],[0,1])",
        "=RANK.AVG(1,[1,2,3],TRUE)",
        "=PERCENTILE.INC([1,2,3],[0.25,0.5])",
        "=PERCENTILE.EXC([1,2,3],[0.25,0.5])",
        "=QUARTILE.INC([1,2,3],[1,2])",
        "=QUARTILE.EXC([1,2,3],[1,2])",
        "=PERCENTRANK.INC([1,2,3],1,[2,3])",
        "=PERCENTRANK.EXC([1,2,3],1,[2,3])",
        "=STANDARDIZE([1,2],[0,1],2)",
        "=STANDARDIZE([1,2],0,[1,2])",
    ] {
        assert_eq!(
            evaluate(&mut p, &at, text).error_kind(),
            Some(ErrorKind::Value),
            "{text}"
        );
    }
}

#[test]
fn r89_ranked_functions_preserve_source_error_details_even_in_empty_pairs() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[(0, 0, "=NOT(1)")]);
    let at = p.cell(b, 0, 8);
    let original = evaluate(&mut p, &at, "=A1");
    for text in [
        "=KURT(A1)",
        "=MODE.MULT(A1)",
        "=RANK.EQ(1,A1)",
        "=PERCENTILE.INC(A1,0.5)",
        "=PERCENTRANK.INC(A1,1)",
        "=STANDARDIZE(A1,0,1)",
        "=CORREL(A1:A3,B1:B3)",
        "=FORECAST.LINEAR(1,A1:A3,B1:B3)",
    ] {
        assert!(
            crate::same::same_value(&evaluate(&mut p, &at, text), &original),
            "{text}"
        );
    }
    p.apply(vec![Operation::SetValue {
        at: p.cell(b, 3, 1),
        value: Value::text("bad"),
    }]);
    assert_eq!(
        evaluate(&mut p, &at, "=CORREL(A4:A6,B4:B6)").error_kind(),
        Some(ErrorKind::Value)
    );
}

#[test]
fn numeric_boundaries_follow_the_captures() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[]);
    let at = p.cell(b, 0, 8);
    for (text, kind) in [
        ("=KURT(1,2,3)", ErrorKind::Div0),
        ("=SKEW.P(1,2)", ErrorKind::Div0),
        ("=STEYX([1,2],[3,4])", ErrorKind::Div0),
        ("=CORREL([1,2],[3,3])", ErrorKind::Div0),
        ("=MODE.MULT([1,2,3])", ErrorKind::NotAvailable),
        ("=RANK.EQ(4,[1,2,3])", ErrorKind::NotAvailable),
        ("=PERCENTRANK.EXC([],2)", ErrorKind::NotAvailable),
        ("=PERCENTILE.EXC([1,2,3,4],0.1)", ErrorKind::Num),
        ("=QUARTILE.INC([1,2],-0.5)", ErrorKind::Num),
        ("=STANDARDIZE(5,3,0)", ErrorKind::Num),
    ] {
        assert_eq!(evaluate(&mut p, &at, text).error_kind(), Some(kind), "{text}");
    }
    for (text, n) in [
        ("=STANDARDIZE(1e308,-1e308,1e308)", 2.0),
        ("=PERCENTILE.INC([-1e308,1e308],0.5)", 0.0),
        ("=PERCENTRANK.EXC([2],2)", 1.0),
        ("=PERCENTRANK.INC([2,2,2],2)", 0.0),
        ("=PERCENTRANK.INC([0,1],1e-20,16)", 0.0),
        ("=SLOPE([1,1,1],[1e-320,2e-320,3e-320])", 0.0),
        ("=FORECAST.LINEAR(4,[1,1,1],[1e-320,2e-320,3e-320])", 1.0),
        (
            "=FORECAST.LINEAR(1e308,[1e-308,2e-308,3e-308],[1e-308,2e-308,3e-308])",
            1e308,
        ),
        ("=SLOPE([3e300,5e300,7e300],[1e300,2e300,3e300])", 2.0),
    ] {
        let result = evaluate(&mut p, &at, text);
        assert!(
            matches!(result,Value::Literal(Literal::Number(actual))if(actual-n).abs()<=1e-12*n.abs().max(1.0)),
            "{text}: {result:?}"
        );
    }
}

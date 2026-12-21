//! Strict types, shape preservation, Unicode and bounded outputs.
use super::formula_math::{evaluate, number};
use super::wire::Page;
use crate::*;

#[test]
fn text_queries_preserve_list_and_array_kinds_and_nested_error_positions() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[]);
    let at = p.cell(b, 0, 8);
    let calls = [
        "LEN(A1)",
        "LEFT(A1,2)",
        "RIGHT(A1,2)",
        "MID(A1,1,1)",
        "FIND(\"a\",A1)",
        "SEARCH(\"a\",A1)",
        "REPLACE(A1,1,1,\"x\")",
        "SUBSTITUTE(A1,\"a\",\"x\")",
        "REPT(A1,1)",
        "TRIM(A1)",
        "CLEAN(A1)",
        "UPPER(A1)",
        "LOWER(A1)",
        "PROPER(A1)",
        "EXACT(A1,\"a:b\")",
        "T(A1)",
        "TEXTBEFORE(A1,\":\")",
        "TEXTAFTER(A1,\":\")",
        "TEXTSPLIT(A1,\":\")",
        "CODE(A1)",
        "UNICODE(A1)",
        "ENCODEURL(A1)",
        "VALUETOTEXT(A1)",
    ];
    for input in [
        Value::from(List::new()),
        List::from_slots([Slot::new(Value::text("a:b"))]).unwrap().into(),
        Array::from_rows(vec![vec![Slot::new(Value::text("a:b")); 2]; 2])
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
        value: List::from_slots([Slot::new(Value::text("a:b")), Slot::new(Object::new().into())])
            .unwrap()
            .into(),
    }]);
    for call in calls {
        let Value::List(result) = evaluate(&mut p, &at, &format!("={call}")) else {
            panic!("List")
        };
        let Value::Error(error) = result.get(1).and_then(Slot::value).unwrap() else {
            panic!("Nested error")
        };
        assert_eq!(error.kind, ErrorKind::Value);
        assert_eq!(
            error.reason.as_ref().unwrap().argument,
            if call.starts_with("FIND") || call.starts_with("SEARCH") {
                2
            } else {
                1
            }
        );
    }
}

#[test]
fn text_output_limit_counts_graphemes_and_guards_expanding_operations() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[]);
    let at = p.cell(b, 0, 8);
    number(&evaluate(&mut p, &at, "=LEN(REPT(\"a\",32767))"), 32767.0);
    number(&evaluate(&mut p, &at, "=LEN(REPT(\"🇦\",65534))"), 32767.0);
    for text in [
        "=REPT(\"a\",32768)",
        "=REPT(\"🇦\",1e100)",
        "=UPPER(REPT(\"ß\",16384))",
        "=CONCAT(REPT(\"a\",16384),REPT(\"b\",16384))",
        "=SUBSTITUTE(REPT(\"a\",32767),\"a\",\"aa\")",
        "=REPLACE(REPT(\"a\",32767),1,0,\"x\")",
        "=ENCODEURL(REPT(\" \",11000))",
        "=VALUETOTEXT(REPT(\"\"\"\",16384),1)",
        "=ARRAYTOTEXT(REPT(\"a\",32767),1)",
    ] {
        assert_eq!(
            evaluate(&mut p, &at, text).error_kind(),
            Some(ErrorKind::Value),
            "{text}"
        );
    }
}

#[test]
fn windows_codes_round_trip_and_search_folds_without_splitting_graphemes() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[]);
    let at = p.cell(b, 0, 8);
    let input = List::from_slots((1..=255).map(|n| Slot::new(Value::number(n as f64)))).unwrap();
    p.apply(vec![Operation::SetValue {
        at: p.cell(b, 0, 0),
        value: input.into(),
    }]);
    let Value::List(result) = evaluate(&mut p, &at, "=CODE(CHAR(A1))") else {
        panic!("List")
    };
    for n in 1..=255 {
        number(result.get(n - 1).and_then(Slot::value).unwrap(), n as f64);
    }
    for text in [
        "=SEARCH(\"STRASSE\",\"Straße\")",
        "=SEARCH(\"stra?e\",\"Straße\")",
        "=SEARCH(\"x?z\",\"x👨‍👩‍👧‍👦z\")",
        "=SEARCH(\"~*\",\"*\")",
    ] {
        number(&evaluate(&mut p, &at, text), 1.0);
    }
    assert_eq!(
        evaluate(&mut p, &at, "=UNICHAR(55296)").error_kind(),
        Some(ErrorKind::NotAvailable)
    );
}

#[test]
fn r89_text_functions_keep_source_errors_and_evaluate_selected_fallbacks_only() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[(0, 0, "=NOT(1)")]);
    let at = p.cell(b, 0, 8);
    let source = evaluate(&mut p, &at, "=A1");
    for text in [
        "=LEN(A1)",
        "=LEFT(A1,1/0)",
        "=FIND(\"a\",A1,1/0)",
        "=TEXTBEFORE(A1,\":\")",
        "=TEXTSPLIT(A1,\":\")",
        "=CONCAT(\"x\",A1)",
        "=TEXTJOIN(\",\",TRUE,A1)",
    ] {
        assert!(crate::same::same_value(&evaluate(&mut p, &at, text), &source), "{text}");
    }
    for (text, expected) in [
        ("=TEXTBEFORE(\"a:b\",\":\",1,0,0,1/0)", "a"),
        ("=TEXTAFTER(\"abc\",\":\",1,0,0,\"missing\")", "missing"),
    ] {
        assert!(
            matches!(evaluate(&mut p,&at,text),Value::Literal(Literal::Text(t))if t.as_ref()==expected),
            "{text}"
        );
    }
    let Value::Array(split) = evaluate(&mut p, &at, "=TEXTSPLIT(\"a,b;c\",\",\",\";\")") else {
        panic!("Array")
    };
    assert!(split.get(1, 1).and_then(Slot::value).unwrap().is_empty());
    let Value::List(split) = evaluate(&mut p, &at, "=TEXTSPLIT(\"a,b\",\",\")") else {
        panic!("List")
    };
    assert_eq!(split.len(), 2);
}

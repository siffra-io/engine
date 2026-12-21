//! R211: Grid values, reason codes and limits through the byte API.

use super::formula_math::evaluate;
use super::wire::Page;
use crate::*;

fn assert_reason(result: Value, code: &str, argument: u32) {
    let Value::Error(error) = result else {
        panic!("expected {code}, got {result:?}");
    };
    assert_eq!(error.kind, ErrorKind::Value);
    let reason = error.reason.as_ref().unwrap();
    assert_eq!(&*reason.code, code);
    assert_eq!(reason.argument, argument);
}

#[test]
fn r211_patterns_report_the_unsupported_feature_and_preserve_existing_errors() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let grid = page.grid("Sheet", &[]);
    let at = page.cell(grid, 0, 8);
    for (pattern, code) in [
        ("(?=a)", "regex_lookahead_not_supported"),
        ("(?<!b)", "regex_lookbehind_not_supported"),
        ("a(*pla:b)", "regex_lookahead_not_supported"),
        ("(*plb:a)b", "regex_lookbehind_not_supported"),
        ("a(*negative_lookahead:b)", "regex_lookahead_not_supported"),
        ("(*non_atomic_positive_lookbehind:a)b", "regex_lookbehind_not_supported"),
        ("a(?*b)", "regex_lookahead_not_supported"),
        ("(?<*a)b", "regex_lookbehind_not_supported"),
        (r"(a)\1", "regex_backreference_not_supported"),
        (r"(a)\g1", "regex_backreference_not_supported"),
        (r"(a)\g-1", "regex_backreference_not_supported"),
        (r"(?<x>a)\k<x>", "regex_backreference_not_supported"),
        ("(?P<x>a)(?P=x)", "regex_backreference_not_supported"),
        (r"[\g1]", "invalid_regex_pattern"),
        (r"[\1]", "invalid_regex_pattern"),
        ("(*NOTREAL:a)", "invalid_regex_pattern"),
        ("[", "invalid_regex_pattern"),
    ] {
        let result = evaluate(&mut page, &at, &format!(r#"=REGEXTEST("a","{pattern}")"#));
        assert_reason(result, code, 2);
    }
    for (pattern, source) in [
        (r"[()?=]", "("),
        (r"\(\?=", "(?="),
        (r"\(\*pla:b\)", "(*pla:b)"),
        (r"\\g1", r"\g1"),
        ("[(*pla:b)]", "("),
        ("(?x)a # (?=x) (*pla:b)", "a"),
    ] {
        let result = evaluate(&mut page, &at, &format!(r#"=REGEXTEST("{source}","{pattern}")"#));
        assert!(
            matches!(result, Value::Literal(Literal::Boolean(true))),
            "{pattern}: {result:?}"
        );
    }

    let input = page.cell(grid, 0, 0);
    let original = evaluate(&mut page, &input, "=1/0");
    page.apply(vec![Operation::SetValue {
        at: input,
        value: original.clone(),
    }]);
    let Value::Error(original) = original else {
        panic!("expected division error")
    };
    for formula in [
        r#"=REGEXTEST(A1,"[")"#,
        r#"=REGEXEXTRACT("a",A1)"#,
        r#"=REGEXREPLACE("a","a",A1)"#,
    ] {
        let result = evaluate(&mut page, &at, formula);
        let Value::Error(error) = result else {
            panic!("{formula}: {result:?}")
        };
        assert_eq!(error, original);
    }
}

#[test]
fn r211_extraction_contains_lists_and_keeps_outer_positions() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let grid = page.grid("Sheet", &[]);
    let at = page.cell(grid, 0, 8);
    let a1 = page.cell(grid, 0, 0);
    let slots = [Slot::new(Value::text("a1 b2")), Slot::new(Object::new().into())];
    for input in [
        Value::from(List::from_slots(slots.clone()).unwrap()),
        Value::from(Array::from_rows(vec![slots.to_vec()]).unwrap()),
    ] {
        page.apply(vec![Operation::SetValue {
            at: a1.clone(),
            value: input.clone(),
        }]);
        let result = evaluate(&mut page, &at, r#"=REGEXEXTRACT(A1,"[0-9]",1)"#);
        let (first, second) = match (&input, &result) {
            (Value::List(_), Value::List(list)) => {
                assert_eq!(list.len(), 2);
                (list.get(0), list.get(1))
            }
            (Value::Array(_), Value::Array(array)) => {
                assert_eq!((array.rows(), array.columns()), (1, 2));
                (array.get(0, 0), array.get(0, 1))
            }
            _ => panic!("{result:?}"),
        };
        let Value::List(matches) = first.and_then(Slot::value).unwrap() else {
            panic!("expected contained List")
        };
        assert_eq!(matches.len(), 2);
        assert!(
            matches!(matches.get(1).and_then(Slot::value), Some(Value::Literal(Literal::Text(text))) if text.as_ref() == "2")
        );
        assert_reason(
            second.and_then(Slot::value).unwrap().clone(),
            "unsupported_nested_value",
            1,
        );
    }
}

#[test]
fn r211_caps_expanded_patterns_and_repeated_scans() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let grid = page.grid("Sheet", &[]);
    let at = page.cell(grid, 0, 8);
    let formula = r#"=REGEXTEST("a","(ab){1000000}")"#;
    assert_reason(evaluate(&mut page, &at, formula), "regex_pattern_too_large", 2);

    let result = evaluate(&mut page, &at, r#"=REGEXEXTRACT(REPT("a",12000),"a",1)"#);
    assert!(matches!(result, Value::List(list) if list.len() == 12000));
    let formula = r#"=REGEXEXTRACT(REPT("a",12000),".*z|a",1)"#;
    assert_reason(evaluate(&mut page, &at, formula), "regex_work_limit", 1);
}

#[test]
fn r211_many_greedy_scalar_runs_keep_exact_results() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let grid = page.grid("Sheet", &[]);
    let at = page.cell(grid, 0, 8);
    for (input, pattern, expected) in [("a", "a+", "a"), ("abc", "[a-z]+", "abc"), ("é", "(?i)(É+)", "é")] {
        let formula = format!(r#"=REGEXEXTRACT(REPT("{input} ",8000),"{pattern}",1)"#);
        let Value::List(matches) = evaluate(&mut page, &at, &formula) else {
            panic!("expected all matches for {pattern}");
        };
        assert_eq!(matches.len(), 8000);
        assert!(matches.iter().all(|slot| {
            matches!(slot.value(), Some(Value::Literal(Literal::Text(value))) if &**value == expected)
        }));
        let formula = format!(r#"=REGEXREPLACE(REPT("{input} ",8000),"{pattern}","_")"#);
        let result = evaluate(&mut page, &at, &formula);
        assert!(matches!(result, Value::Literal(Literal::Text(value)) if *value == "_ ".repeat(8000)));
    }

    let result = evaluate(&mut page, &at, r#"=REGEXEXTRACT(REPT("a ",10000),"a+",1)"#);
    assert!(matches!(result, Value::List(matches) if matches.len() == 10000));
}

#[test]
fn r211_each_list_item_has_its_own_work_budget() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let inputs: Vec<String> = (0..10_000).map(|row| format!("word{row} other{row}")).collect();
    let cells: Vec<(u32, u32, &str)> = inputs
        .iter()
        .enumerate()
        .map(|(row, text)| (row as u32, 0, text.as_str()))
        .collect();
    let grid = page.grid("Sheet", &cells);
    let at = page.cell(grid, 0, 3);
    for (formula, expected) in [
        (r#"=REGEXTEST(A1:A10000,"\w+")"#, None),
        (r#"=REGEXTEST(A1:A10000,"(\w+)\s(\w+)")"#, None),
        (r#"=REGEXEXTRACT(A1:A10000,"\w+")"#, Some("word")),
        (r#"=REGEXEXTRACT(A1:A10000,"(\w+)\s(\w+)",2)"#, None),
        (r#"=REGEXREPLACE(A1:A10000,"(\w+)\s(\w+)","$2 $1")"#, Some("other")),
    ] {
        let Value::Array(array) = evaluate(&mut page, &at, formula) else {
            panic!("{formula}: expected an Array");
        };
        assert_eq!(array.rows(), 10_000, "{formula}");
        for row in 0..array.rows() {
            let value = array.get(row, 0).and_then(Slot::value).unwrap();
            match (value, expected) {
                (Value::Literal(Literal::Boolean(true)), None) | (Value::List(_), None) => {}
                (Value::Literal(Literal::Text(text)), Some(start)) if text.starts_with(start) => {}
                _ => panic!("{formula} row {row}: {value:?}"),
            }
        }
    }
}

#[test]
fn r211_formulas_of_one_run_share_compiled_patterns_by_case_and_groups() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let rows = 100;
    let texts: Vec<[String; 6]> = (0..rows)
        .map(|row| {
            [
                r#"=REGEXTEST("ABC","abc")"#.to_string(),
                r#"=REGEXTEST("ABC","abc",1)"#.to_string(),
                r#"=REGEXEXTRACT("ab","(a)(b)",2)"#.to_string(),
                r#"=REGEXEXTRACT("ab","(a)(b)")"#.to_string(),
                r#"=REGEXTEST("ab","(?<=a)b")"#.to_string(),
                // More distinct patterns than the cache holds.
                format!(r#"=REGEXTEST("k{row}","^k{row}$")"#),
            ]
        })
        .collect();
    let mut cells = Vec::new();
    for (row, formulas) in texts.iter().enumerate() {
        for (column, formula) in formulas.iter().enumerate() {
            cells.push((row as u32, column as u32, formula.as_str()));
        }
    }
    let grid = page.grid("Sheet", &cells);
    let at = page.cell(grid, 0, 8);
    for row in 1..=rows {
        let read = |page: &mut Page, column: char| evaluate(page, &at, &format!("={column}{row}"));
        assert!(matches!(read(&mut page, 'A'), Value::Literal(Literal::Boolean(false))));
        assert!(matches!(read(&mut page, 'B'), Value::Literal(Literal::Boolean(true))));
        assert!(matches!(read(&mut page, 'C'), Value::List(groups) if groups.len() == 2));
        assert!(matches!(read(&mut page, 'D'), Value::Literal(Literal::Text(text)) if &*text == "ab"));
        assert_reason(read(&mut page, 'E'), "regex_lookbehind_not_supported", 2);
        assert!(matches!(read(&mut page, 'F'), Value::Literal(Literal::Boolean(true))));
    }
}

#[test]
fn r211_weights_large_matchers_and_groups_before_each_search() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let grid = page.grid("Sheet", &[]);
    let at = page.cell(grid, 0, 8);
    for replacement in ["_", "$1975_"] {
        let formula = format!(r#"=REGEXREPLACE(REPT("b",2000),REPT("(a?)",1975),"{replacement}")"#);
        assert_reason(evaluate(&mut page, &at, &formula), "regex_work_limit", 1);
    }
    let result = evaluate(&mut page, &at, r#"=REGEXEXTRACT(REPT("a",512),REPT("(a?)",1975))"#);
    assert!(matches!(result, Value::Literal(Literal::Text(value)) if value.len() == 512));
    let formula = r#"=REGEXREPLACE(REPT("a",512),REPT("(a?)",1975),"$1975_")"#;
    assert_reason(evaluate(&mut page, &at, formula), "regex_work_limit", 1);

    let result = evaluate(&mut page, &at, r#"=REGEXREPLACE("ab bc","\b(b)(c)\b","$2$1")"#);
    assert!(matches!(result, Value::Literal(Literal::Text(value)) if &*value == "ab cb"));
}

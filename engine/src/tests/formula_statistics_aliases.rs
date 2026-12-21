//! R188: older names use the modern typed statistics through the byte API.
use super::formula_math::{evaluate, number};
use super::wire::Page;
use crate::same::same_value;
use crate::*;

const ALIASES: &[(&str, &str, &str, &str)] = &[
    ("STDEV", "STDEV.S", "[2,4,4,6]", "[2,TRUE,6]"),
    ("STDEVP", "STDEV.P", "[2,4,4,6]", "[2,TRUE,6]"),
    ("VAR", "VAR.S", "[2,4,4,6]", "[2,TRUE,6]"),
    ("VARP", "VAR.P", "[2,4,4,6]", "[2,TRUE,6]"),
    ("COVAR", "COVARIANCE.P", "[2,4,6],{1,2,3}", "[2,TRUE,6],[1,2,3]"),
    (
        "FORECAST",
        "FORECAST.LINEAR",
        "[4,5],[3,5,7],{1,2,3}",
        "4,[3,TRUE,7],[1,2,3]",
    ),
    ("MODE", "MODE.SNGL", "[3,3,1,1,2]", "[3,TRUE,3]"),
    ("PERCENTILE", "PERCENTILE.INC", "[1,2,3,4],.25", "[1,2,3,4],[.25]"),
    (
        "PERCENTRANK",
        "PERCENTRANK.INC",
        "[1,2,3,4],[1,2,3],4",
        "[1,2,3,4],2,[4]",
    ),
    ("QUARTILE", "QUARTILE.INC", "[1,2,3,4],1", "[1,2,3,4],[1]"),
    ("RANK", "RANK.EQ", "[3,2,1],[3,2,2,1]", "2,[3,2,2,1],TRUE"),
];

#[test]
fn r188_aliases_keep_the_modern_values_types_and_argument_reads() {
    let functions = crate::shapes::shaped();
    for &(older, modern, _, _) in ALIASES {
        let old = functions.entry(functions.id(older).unwrap()).unwrap();
        let new = functions.entry(functions.id(modern).unwrap()).unwrap();
        assert_eq!((old.min, old.max), (new.min, new.max), "{older}");
        assert_eq!(old.definition.params, new.definition.params, "{older}");
    }
    let mut page = Page::with_functions(functions);
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    for &(older, modern, good, bad) in ALIASES {
        let expected = evaluate(&mut page, &at, &format!("={modern}({good})"));
        assert!(expected.error_kind().is_none(), "{modern}: {expected:?}");
        let actual = evaluate(&mut page, &at, &format!("={older}({good})"));
        assert!(same_value(&actual, &expected), "{older}: {actual:?} vs {expected:?}");
        let error = evaluate(&mut page, &at, &format!("={older}({bad})"));
        let Value::Error(error) = error else {
            panic!("{older}: {error:?}")
        };
        assert_eq!(error.kind, ErrorKind::Value, "{older}");
        assert_eq!(error.reason.as_ref().unwrap().function.as_deref(), Some(older));
    }
    number(&evaluate(&mut page, &at, "=STDEVP(3)"), 0.0);
    number(&evaluate(&mut page, &at, "=VARP(3)"), 0.0);
    number(&evaluate(&mut page, &at, "=COVAR([1],[2])"), 0.0);
    number(&evaluate(&mut page, &at, "=MODE(3,3,1,1)"), 3.0);
    for text in ["=STDEV(3)", "=VAR(3)"] {
        assert_eq!(evaluate(&mut page, &at, text).error_kind(), Some(ErrorKind::Div0));
    }
}

#[test]
fn r188_aliases_work_as_function_values_and_keep_propagated_errors() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[(0, 0, "=SQRT(-1)")]);
    let at = page.cell(block, 0, 8);
    for name in ["STDEV", "STDEVP", "VAR", "VARP", "MODE"] {
        let Value::List(values) = evaluate(&mut page, &at, &format!("=BYCOL({{1,2;1,2}},{name})")) else {
            panic!("{name} should give one result per column");
        };
        assert_eq!(values.len(), 2);
    }
    let source = evaluate(&mut page, &at, "=A1");
    for &(older, _, _, _) in ALIASES {
        let args = match older {
            "COVAR" => "A1,[2]",
            "FORECAST" => "3,A1,[2]",
            "PERCENTILE" | "QUARTILE" | "PERCENTRANK" => "A1,1",
            "RANK" => "1,A1",
            _ => "A1",
        };
        let actual = evaluate(&mut page, &at, &format!("={older}({args})"));
        assert!(same_value(&actual, &source), "{older}: {actual:?} vs {source:?}");
    }
}

#[test]
fn r188_stored_aliases_keep_their_names_and_follow_edits_and_undo() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid(
        "Sheet",
        &[
            (0, 0, "1"),
            (1, 0, "2"),
            (2, 0, "3"),
            (0, 1, "3"),
            (1, 1, "5"),
            (2, 1, "7"),
            (0, 3, "=PERCENTILE(A1:A3,.5)"),
            (1, 3, "=RANK(2,A1:A3)"),
            (2, 3, "=FORECAST([4,5],B1:B3,A1:A3)"),
        ],
    );
    let at = page.cell(block, 0, 8);
    number(&evaluate(&mut page, &at, "=D1"), 2.0);
    number(&evaluate(&mut page, &at, "=D2"), 2.0);
    let Ok(Answer::CellInfo(info)) = page.ask(Asked::CellInfo(page.cell(block, 0, 3))) else {
        panic!("missing formula");
    };
    assert!(info.formula.unwrap().starts_with("=PERCENTILE("));
    let edited = page.apply(vec![Operation::SetValue {
        at: page.cell(block, 0, 0),
        value: Value::number(7.0),
    }]);
    number(&evaluate(&mut page, &at, "=D1"), 3.0);
    number(&evaluate(&mut page, &at, "=D2"), 3.0);
    assert!(matches!(evaluate(&mut page, &at, "=D3"), Value::List(values) if values.len() == 2));
    assert!(evaluate(&mut page, &at, "=D4").is_empty());
    assert!(evaluate(&mut page, &at, "=E3").is_empty());
    assert!(matches!(
        page.send(Request::Undo(edited.record.clone())),
        Reply::Undo(Ok(_))
    ));
    number(&evaluate(&mut page, &at, "=D1"), 2.0);
    assert!(matches!(page.send(Request::Redo(edited.record)), Reply::Redo(Ok(_))));
    number(&evaluate(&mut page, &at, "=D1"), 3.0);
}

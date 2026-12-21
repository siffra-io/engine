//! R238: TEXT and FIXED through a host formatter. The fake here answers
//! what it was asked, so each test reads the code, the kind and the number
//! the engine sent; the real formatter is tested through the wasm.

use super::formula_math::evaluate;
use super::wire::Page;
use crate::format_host::{FormatAsk, FormatValue};
use crate::*;

/// `code|kind|number`, with `|cell` when the code is the cell's own, or
/// `code|text` for Text. The code `bad` is no code.
fn fake(ask: &FormatAsk<'_>) -> Option<String> {
    if ask.code == "bad" {
        return None;
    }
    Some(match ask.value {
        FormatValue::Text(text) => format!("{}|{text}", ask.code),
        value => format!(
            "{}|{}|{}{}",
            ask.code,
            value.kind(),
            value.number(),
            if ask.cell { "|cell" } else { "" }
        ),
    })
}

fn page() -> (Page, BlockId) {
    let mut page = Page::with_functions(crate::shapes::shaped());
    page.engine.document_mut().calc.formatter = Some(fake);
    let grid = page.grid("Sheet", &[(0, 0, "1234.5"), (1, 0, "Due"), (2, 0, "7")]);
    (page, grid)
}

fn text(value: &Value) -> &str {
    match value {
        Value::Literal(Literal::Text(text)) => text,
        other => panic!("{other:?}"),
    }
}

fn reason(value: &Value) -> (ErrorKind, String) {
    match value {
        Value::Error(error) => (
            error.kind,
            error.reason.as_ref().map(|r| r.code.to_string()).unwrap_or_default(),
        ),
        other => panic!("{other:?}"),
    }
}

fn format(code: &str) -> Operation {
    Operation::AddStyle {
        look: LookParts {
            number_format: Some(code.into()),
            ..LookParts::default()
        },
    }
}

#[test]
fn r238_text_with_a_format_asks_the_host_for_each_kind_of_value() {
    let (mut p, grid) = page();
    let at = p.cell(grid, 0, 8);
    for (formula, shown) in [
        ("=TEXT(1234.5,\"0.00\")", "0.00|0|1234.5"),
        ("=TEXT(A1,\"#,##0\")", "#,##0|0|1234.5"),
        ("=TEXT(DATE(2026,12,20),\"d mmm yyyy\")", "d mmm yyyy|1|20807"),
        ("=TEXT(TIME(12,0,0),\"hh:mm\")", "hh:mm|2|43200000"),
        ("=TEXT(A2,\"@ now\")", "@ now|Due"),
        ("=TEXT(TRUE,\"0\")", "TRUE"),
        ("=TEXT(H1,\"0\")", ""),
        // An empty code is Automatic.
        ("=TEXT(A1,\"\")", "|0|1234.5"),
    ] {
        assert_eq!(text(&evaluate(&mut p, &at, formula)), shown, "{formula}");
    }
    // Item by item, keeping the List.
    let Value::List(list) = evaluate(&mut p, &at, "=TEXT([1,2],\"0\")") else {
        panic!("a List");
    };
    let items: Vec<String> = list.iter().map(|slot| format!("{:?}", slot.value())).collect();
    assert_eq!(items.len(), 2);
    assert!(items[0].contains("0|0|1") && items[1].contains("0|0|2"), "{items:?}");
}

#[test]
fn r238_what_is_not_a_format_code_is_value_with_a_reason() {
    let (mut p, grid) = page();
    let at = p.cell(grid, 0, 8);
    for (formula, kind, code) in [
        ("=TEXT(1,\"bad\")", ErrorKind::Value, "bad_format"),
        // A text never holds "3 days ago".
        ("=TEXT(1,\"[Relative]\")", ErrorKind::Value, "bad_format"),
        ("=TEXT(1,2)", ErrorKind::Value, "expected_text"),
        ("=TEXT(Sheet,\"0\")", ErrorKind::Value, "unsupported_nested_value"),
        ("=FIXED(\"a\")", ErrorKind::Value, "expected_number"),
        ("=FIXED(1,200)", ErrorKind::Value, "too_many_decimals"),
        ("=DOLLAR(12,2)", ErrorKind::NotAvailable, "not_available_yet"),
    ] {
        assert_eq!(
            reason(&evaluate(&mut p, &at, formula)),
            (kind, code.to_string()),
            "{formula}"
        );
    }
    // An error in the value or the format comes back as it is.
    assert_eq!(reason(&evaluate(&mut p, &at, "=TEXT(1/0,\"0\")")).0, ErrorKind::Div0);
    assert_eq!(reason(&evaluate(&mut p, &at, "=TEXT(1,1/0)")).0, ErrorKind::Div0);
}

#[test]
fn r238_text_with_no_format_follows_the_cell_it_reads() {
    let (mut p, grid) = page();
    let at = p.cell(grid, 0, 8);
    // No format anywhere: Automatic, an empty code.
    assert_eq!(text(&evaluate(&mut p, &at, "=TEXT(A1)")), "|0|1234.5|cell");
    assert_eq!(text(&evaluate(&mut p, &at, "=TEXT(A2)")), "Due");
    p.apply(vec![format("0.0"), format("0%"), format("#,##0")]);
    let named = p.apply(vec![Operation::AddNamedStyle {
        name: "Money".into(),
        look: StyleId(3),
    }]);
    let _ = named;
    p.apply(vec![Operation::AddStyle {
        look: LookParts {
            based_on: Some(NamedStyleId(1)),
            ..LookParts::default()
        },
    }]);
    p.apply(vec![
        // A1 has its own format; column C has one; A3's look is based on
        // the named style.
        Operation::SetStyle {
            at: p.cell(grid, 0, 0),
            style: Some(StyleId(1)),
        },
        Operation::SetLineStyle {
            at: Address::block(grid).then(Step::Key(p.data)),
            axis: Axis::Columns,
            line: 2,
            style: Some(StyleId(2)),
        },
        Operation::SetStyle {
            at: p.cell(grid, 2, 0),
            style: Some(StyleId(4)),
        },
        Operation::SetValue {
            at: p.cell(grid, 0, 2),
            value: Value::number(0.5),
        },
    ]);
    for (formula, shown) in [
        ("=TEXT(A1)", "0.0|0|1234.5|cell"),
        ("=TEXT(C1)", "0%|0|0.5|cell"),
        ("=TEXT(A3)", "#,##0|0|7|cell"),
        // A worked-out value has no cell to follow.
        ("=TEXT(A1*2)", "|0|2469|cell"),
        // A format given wins over the cell's.
        ("=TEXT(A1,\"0\")", "0|0|1234.5"),
    ] {
        assert_eq!(text(&evaluate(&mut p, &at, formula)), shown, "{formula}");
    }
}

#[test]
fn r238_text_with_no_format_is_worked_out_again_when_a_format_changes() {
    let (mut p, grid) = page();
    let shown = p.cell(grid, 0, 3);
    let fixed = p.cell(grid, 1, 3);
    p.apply(vec![
        Operation::SetFormula {
            at: shown.clone(),
            text: "=TEXT(A1)".into(),
        },
        Operation::SetFormula {
            at: fixed.clone(),
            text: "=TEXT(A1,\"0\")".into(),
        },
    ]);
    let doc = p.engine.document_mut();
    assert!(doc.calc.volatile.contains(&shown));
    assert!(!doc.calc.volatile.contains(&fixed));
    assert_eq!(text(&doc.result(&shown).unwrap().value), "|0|1234.5|cell");
    // Only A1's format changes: no value the graph files did.
    p.apply(vec![format("0.0")]);
    p.apply(vec![Operation::SetStyle {
        at: p.cell(grid, 0, 0),
        style: Some(StyleId(1)),
    }]);
    let doc = p.engine.document_mut();
    assert_eq!(text(&doc.result(&shown).unwrap().value), "0.0|0|1234.5|cell");
    assert_eq!(text(&doc.result(&fixed).unwrap().value), "0|0|1234.5");
}

#[test]
fn r238_fixed_rounds_in_the_engine_and_writes_through_the_host() {
    let (mut p, grid) = page();
    let at = p.cell(grid, 0, 8);
    for (formula, shown) in [
        ("=FIXED(1234.567)", "#,##0.00|0|1234.57"),
        ("=FIXED(1234.567,1,TRUE)", "0.0|0|1234.6"),
        ("=FIXED(1234.567,0)", "#,##0|0|1235"),
        ("=FIXED(1234.567,-2)", "#,##0|0|1200"),
        // Rounded as ROUND does: the decimal 1.005, not its binary neighbour.
        ("=FIXED(1.005,2)", "#,##0.00|0|1.01"),
        ("=FIXED(-2.5,0)", "#,##0|0|-3"),
        ("=FIXED(H1)", "#,##0.00|0|0"),
    ] {
        assert_eq!(text(&evaluate(&mut p, &at, formula)), shown, "{formula}");
    }
}

#[test]
fn r238_an_engine_with_no_formatter_answers_not_available() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let grid = p.grid("Sheet", &[]);
    let at = p.cell(grid, 0, 8);
    for formula in ["=TEXT(12,\"0.00\")", "=TEXT(12)", "=FIXED(12,2)"] {
        assert_eq!(
            reason(&evaluate(&mut p, &at, formula)),
            (ErrorKind::NotAvailable, "not_available_yet".to_string()),
            "{formula}"
        );
    }
}

#[test]
fn r238_the_formatter_is_handed_to_the_engine_and_kept_across_an_open() {
    let mut engine = Engine::new(crate::shapes::shaped(), || 0.0).formatting(fake);
    assert!(engine.document_mut().calc.formatter.is_some());
    let saved = match engine.reply(Request::Save(false)) {
        Reply::Save(Ok(saved)) => saved,
        other => panic!("{other:?}"),
    };
    assert!(matches!(engine.reply(Request::Open(saved.bytes)), Reply::Open(Ok(_))));
    assert!(engine.document_mut().calc.formatter.is_some());
}

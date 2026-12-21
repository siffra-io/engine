//! R112/R100: statistics use refreshed numeric summaries and survive undo/redo.

use super::wire::Page;
use crate::*;

fn value(page: &mut Page, at: &Address, text: &str) -> Value {
    match page.ask(Asked::Evaluate {
        at: at.clone(),
        text: text.into(),
        overrides: Vec::new(),
    }) {
        Ok(Answer::Evaluate(answer)) => answer.value,
        other => panic!("{text}: {other:?}"),
    }
}

fn number(page: &mut Page, at: &Address, text: &str, expected: f64) {
    let result = value(page, at, text);
    assert!(
        matches!(result, Value::Literal(Literal::Number(n)) if (n-expected).abs() < 1e-10),
        "{text}: {result:?}"
    );
}

#[test]
fn r112_statistics_recalculate_across_summary_boundaries_and_follow_undo() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 3);
    // Fill the slice so edits exercise cached 32-row summaries and mixed-value fallback.
    let mut operations: Vec<_> = (0..1024)
        .map(|row| Operation::SetValue {
            at: page.cell(block, row, 0),
            value: Value::number(f64::from(row + 1)),
        })
        .collect();
    for (row, name) in ["AVERAGE", "MIN", "MAX", "COUNT", "COUNTA", "COUNTBLANK", "VAR.P"]
        .into_iter()
        .enumerate()
    {
        operations.push(Operation::SetFormula {
            at: page.cell(block, row as u32, 2),
            text: format!("={name}(A1:A64)"),
        });
    }
    page.apply(operations);
    for (text, expected) in [
        ("=C1", 32.5),
        ("=C2", 1.0),
        ("=C3", 64.0),
        ("=C4", 64.0),
        ("=C5", 64.0),
        ("=C6", 0.0),
        ("=C7", 341.25),
    ] {
        number(&mut page, &at, text, expected);
    }
    let changed = page.apply(vec![Operation::SetValue {
        at: page.cell(block, 32, 0),
        value: Value::number(100.0),
    }]);
    number(&mut page, &at, "=C1", 33.546875);
    number(&mut page, &at, "=C3", 100.0);
    assert!(matches!(
        page.send(Request::Undo(changed.record.clone())),
        Reply::Undo(Ok(_))
    ));
    number(&mut page, &at, "=C1", 32.5);
    number(&mut page, &at, "=C7", 341.25);
    assert!(matches!(page.send(Request::Redo(changed.record)), Reply::Redo(Ok(_))));
    number(&mut page, &at, "=C3", 100.0);
    page.apply(vec![Operation::SetValue {
        at: page.cell(block, 31, 0),
        value: Value::text(""),
    }]);
    assert_eq!(value(&mut page, &at, "=C1").error_kind(), Some(ErrorKind::Value));
    number(&mut page, &at, "=C4", 63.0);
    number(&mut page, &at, "=C5", 64.0);
    number(&mut page, &at, "=C6", 0.0);
}

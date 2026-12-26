//! R42, R58, R148: what the engine remembers of a formula beside its result
//! (that it is worked out again whatever changed, that it looks at a place,
//! that it picks its reference while calculating) moves with its cell when
//! lines are inserted or deleted. In a filled column each cell's new place is
//! where another one was, and none may lose its mark to its neighbour.

use super::formula_clock::{context, contextual, value};
use super::wire::Page;
use crate::*;

fn insert(page: &mut Page, block: BlockId, at: u32, count: u32) -> Changes {
    page.apply(vec![Operation::InsertLines {
        block,
        axis: Axis::Rows,
        at,
        count,
    }])
}

/// A cell's value as text: values have no `==`.
fn shown(page: &Page, block: BlockId, row: u32, column: u32) -> String {
    format!("{:?}", value(page, &page.cell(block, row, column)))
}

fn column(page: &Page, block: BlockId, column: u32, rows: std::ops::Range<u32>) -> Vec<String> {
    rows.map(|row| shown(page, block, row, column)).collect()
}

fn numbers(values: &[f64]) -> Vec<String> {
    values.iter().map(|n| format!("{:?}", Value::number(*n))).collect()
}

#[test]
fn r148_filled_formulas_that_look_at_a_place_follow_two_row_inserts() {
    for (formula, start) in [("=ROW()", 1.0), ("=ROW()-1", 0.0), ("=ROW(A{n})", 1.0)] {
        let mut page = Page::with_functions(crate::shapes::shaped());
        let texts: Vec<String> = (1..=6).map(|n| formula.replace("{n}", &n.to_string())).collect();
        let cells: Vec<_> = texts
            .iter()
            .enumerate()
            .map(|(row, text)| (row as u32, 1, text.as_str()))
            .collect();
        let block = page.grid("Sheet", &cells);
        for count in 1..=3 {
            insert(&mut page, block, 0, 1);
            let want: Vec<f64> = (0..6).map(|row| start + f64::from(row + count)).collect();
            assert_eq!(
                column(&page, block, 1, count..count + 6),
                numbers(&want),
                "{formula}, {count} inserted"
            );
        }
    }
}

#[test]
fn r58_filled_now_today_and_rand_stay_live_after_a_row_insert_and_a_delete() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let set = |row: u32, column: u32, text: &str, page: &Page| Operation::SetFormula {
        at: page.cell(block, row, column),
        text: text.into(),
    };
    let fill: Vec<Operation> = (0..6)
        .flat_map(|row| [(0, "=NOW()"), (1, "=TODAY()"), (2, "=RAND()")].map(|(c, text)| set(row, c, text, &page)))
        .collect();
    page.apply(fill);
    contextual(&mut page, Request::RecalcVolatile, context(1));
    insert(&mut page, block, 2, 1);
    page.apply(vec![Operation::DeleteLines {
        block,
        axis: Axis::Rows,
        at: 0,
        count: 1,
    }]);
    let rows: Vec<u32> = vec![0, 2, 3, 4, 5];
    let random = |page: &Page| -> Vec<String> { rows.iter().map(|&row| shown(page, block, row, 2)).collect() };
    let before = random(&page);
    let day = 86_400_000.0;
    let later = RecalcContext {
        utc_millis: 10.0 * day,
        offset_minutes: 0,
        seed: 2,
    };
    contextual(&mut page, Request::RecalcVolatile, later);
    let after = random(&page);
    let now = format!("{:?}", Value::Literal(Literal::DateTime(10.0 * day)));
    let today = format!("{:?}", Value::Literal(Literal::Date(10.0)));
    for (index, &row) in rows.iter().enumerate() {
        assert_eq!(shown(&page, block, row, 0), now, "NOW, row {row}");
        assert_eq!(shown(&page, block, row, 1), today, "TODAY, row {row}");
        assert_ne!(before[index], after[index], "RAND, row {row}");
    }
}

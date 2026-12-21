//! Grouping cost is linear in rows and output cells, not in groups squared (R205).
use super::formula_math::evaluate;
use super::wire::Page;
use crate::*;
use std::time::Instant;

fn timed(formula: &str, rows: usize, columns: usize) -> f64 {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let block = p.grid("Sheet", &[]);
    let at = p.cell(block, 0, 9);
    let started = Instant::now();
    let result = evaluate(&mut p, &at, formula);
    let seconds = started.elapsed().as_secs_f64();
    let Value::Array(array) = &result else {
        panic!("{formula}: expected Array, got {result:?}")
    };
    assert_eq!((array.rows(), array.columns()), (rows, columns), "{formula}");
    seconds
}

#[test]
fn r205_many_groups_and_wide_pivots_stay_fast() {
    let limit = if cfg!(debug_assertions) { 20.0 } else { 1.0 };
    let groups = if cfg!(debug_assertions) { 20_000 } else { 100_000 };
    let seconds = timed(
        &format!("=GROUPBY(SEQUENCE({groups}),SEQUENCE({groups}),SUM,0,1)"),
        groups + 1,
        2,
    );
    assert!(seconds < limit, "GROUPBY with {groups} groups took {seconds:.2}s");
    let seconds = timed("=PIVOTBY(SEQUENCE(300),SEQUENCE(300),SEQUENCE(300),SUM,0)", 302, 302);
    assert!(seconds < limit, "300 by 300 PIVOTBY took {seconds:.2}s");
}

#[test]
fn r205_percentof_reads_each_denominator_once() {
    let limit = if cfg!(debug_assertions) { 20.0 } else { 1.0 };
    let groups = if cfg!(debug_assertions) { 20_000 } else { 100_000 };
    let started = Instant::now();
    let mut p = Page::with_functions(crate::shapes::shaped());
    let block = p.grid("Sheet", &[]);
    let at = p.cell(block, 0, 9);
    let result = evaluate(
        &mut p,
        &at,
        &format!("=GROUPBY(SEQUENCE({groups}),SEQUENCE({groups}),PERCENTOF,0,1)"),
    );
    let seconds = started.elapsed().as_secs_f64();
    let Value::Array(array) = &result else {
        panic!("expected Array, got {result:?}")
    };
    assert_eq!((array.rows(), array.columns()), (groups + 1, 2));
    assert!(seconds < limit, "PERCENTOF over {groups} groups took {seconds:.2}s");
}

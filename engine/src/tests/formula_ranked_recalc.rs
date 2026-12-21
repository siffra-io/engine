//! R80/R84/R112: dependencies, undo and intentional placement for ranked functions.
use super::formula_math::{evaluate, number};
use super::wire::Page;
use crate::*;

#[test]
fn r112_ranked_datasets_recalculate_and_undo_without_changing_query_shapes() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid(
        "Sheet",
        &[
            (0, 0, "1"),
            (1, 0, "2"),
            (2, 0, "3"),
            (0, 1, "3"),
            (1, 1, "5"),
            (2, 1, "7"),
            (0, 3, "=PERCENTILE.INC(A1:A3,0.5)"),
            (1, 3, "=RANK.EQ(2,A1:A3)"),
            (2, 3, "=FORECAST.LINEAR(4,B1:B3,A1:A3)"),
            (3, 3, "=RANK.EQ([1,2,3],A1:A3)"),
        ],
    );
    let at = p.cell(b, 0, 8);
    number(&evaluate(&mut p, &at, "=D1"), 2.0);
    number(&evaluate(&mut p, &at, "=D2"), 2.0);
    number(&evaluate(&mut p, &at, "=D3"), 9.0);
    let edited = p.apply(vec![Operation::SetValue {
        at: p.cell(b, 0, 0),
        value: Value::number(4.0),
    }]);
    number(&evaluate(&mut p, &at, "=D1"), 3.0);
    number(&evaluate(&mut p, &at, "=D2"), 3.0);
    assert!(matches!(evaluate(&mut p,&at,"=D4"),Value::List(v)if v.len()==3));
    assert!(matches!(
        p.send(Request::Undo(edited.record.clone())),
        Reply::Undo(Ok(_))
    ));
    number(&evaluate(&mut p, &at, "=D3"), 9.0);
    assert!(matches!(p.send(Request::Redo(edited.record)), Reply::Redo(Ok(_))));
    number(&evaluate(&mut p, &at, "=D1"), 3.0);
}

#[test]
fn r84_modes_and_rank_queries_remain_contained_until_spill_and_shrink_cleanly() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid(
        "Sheet",
        &[
            (0, 0, "=MODE.MULT(3,3,1,1)"),
            (0, 2, "=SPILL(MODE.MULT(3,3,1,1))"),
            (0, 4, "=RANK.EQ({1,2;3,4},[1,2,3,4])"),
        ],
    );
    let at = p.cell(b, 0, 8);
    assert!(matches!(evaluate(&mut p,&at,"=A1"),Value::List(v)if v.len()==2));
    for text in ["=A2", "=B1", "=E2", "=F1"] {
        assert!(evaluate(&mut p, &at, text).is_empty(), "{text}");
    }
    number(&evaluate(&mut p, &at, "=C2"), 1.0);
    p.apply(vec![Operation::SetFormula {
        at: p.cell(b, 0, 2),
        text: "=SPILL(MODE.MULT(3,3,1))".into(),
    }]);
    assert!(evaluate(&mut p, &at, "=C2").is_empty());
}

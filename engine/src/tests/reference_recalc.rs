//! R209: dynamically selected reads, structural edits and resumable evaluation.
use super::formula_math::{evaluate, number};
use super::wire::Page;
use crate::*;

fn shown(p: &Page, b: BlockId, r: u32, c: u32) -> Value {
    p.engine.document().result(&p.cell(b, r, c)).unwrap().value
}

#[test]
fn r209_computed_selectors_change_dependencies_and_can_enter_and_leave_cycles() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid(
        "Sheet",
        &[
            (0, 0, "0"),
            (0, 1, "=A1+1"),
            (0, 3, "4"),
            (1, 3, "8"),
            (2, 3, "16"),
            (3, 3, "=INDEX(D1:D4,B1)"),
            (0, 4, "=SUM(D1:INDEX(D1:D4,B1))"),
            (0, 5, "=ROW(INDEX(D1:D4,B1))"),
            (0, 6, "=ISREF(INDEX(D1:D4,B1))"),
        ],
    );
    for (input, want, sum, row) in [(1., 8., 12., 2.), (2., 16., 28., 3.), (0., 4., 4., 1.)] {
        p.apply(vec![Operation::SetValue {
            at: p.cell(b, 0, 0),
            value: Value::number(input),
        }]);
        number(&shown(&p, b, 3, 3), want);
        number(&shown(&p, b, 0, 4), sum);
        number(&shown(&p, b, 0, 5), row);
    }
    let change = p.apply(vec![Operation::SetValue {
        at: p.cell(b, 0, 0),
        value: Value::number(3.),
    }]);
    assert_eq!(shown(&p, b, 3, 3).error_kind(), Some(ErrorKind::Cycle));
    assert_eq!(shown(&p, b, 0, 4).error_kind(), Some(ErrorKind::Cycle));
    assert!(matches!(shown(&p, b, 0, 6), Value::Literal(Literal::Boolean(true))));
    p.send(Request::Undo(change.record));
    number(&shown(&p, b, 3, 3), 4.);
    p.apply(vec![Operation::SetValue {
        at: p.cell(b, 0, 0),
        value: Value::number(3.),
    }]);
    assert_eq!(shown(&p, b, 3, 3).error_kind(), Some(ErrorKind::Cycle));
    p.apply(vec![Operation::SetValue {
        at: p.cell(b, 0, 0),
        value: Value::number(1.),
    }]);
    number(&shown(&p, b, 3, 3), 8.);
    number(&shown(&p, b, 0, 4), 12.);
}

#[test]
fn r209_dynamic_range_envelopes_track_cells_between_endpoint_sources() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid(
        "Sheet",
        &[
            (0, 0, "1"),
            (1, 1, "=A1*2"),
            (2, 2, "3"),
            (0, 8, "=SUM(A1:INDEX(C3:C4,1))"),
        ],
    );
    number(&shown(&p, b, 0, 8), 6.);
    p.apply(vec![Operation::SetValue {
        at: p.cell(b, 0, 0),
        value: Value::number(5.),
    }]);
    number(&shown(&p, b, 0, 8), 18.);
    let replaced = p.apply(vec![Operation::SetFormula {
        at: p.cell(b, 0, 8),
        text: "=SUM(99)".into(),
    }]);
    number(&shown(&p, b, 0, 8), 99.);
    p.send(Request::Undo(replaced.record));
    number(&shown(&p, b, 0, 8), 18.);
}

#[test]
fn r209_selected_references_follow_renames_line_inserts_deletes_and_undo() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let data = p.grid("Data", &[(0, 0, "4"), (1, 0, "8"), (2, 0, "16")]);
    let b = p.grid(
        "Sheet",
        &[
            (0, 0, "=INDEX(Data!A1:A3,2)"),
            (0, 1, "=ROW(INDEX(Data!A1:A3,2))"),
            (0, 2, "=FORMULATEXT(A1)"),
        ],
    );
    p.apply(vec![Operation::RenameBlock {
        block: data,
        name: "Sales records".into(),
    }]);
    assert!(matches!(shown(&p,b,0,2),Value::Literal(Literal::Text(t)) if &*t=="=INDEX('Sales records'!A1:A3, 2)"));
    let change = p.apply(vec![Operation::InsertLines {
        block: data,
        axis: Axis::Rows,
        at: 0,
        count: 1,
    }]);
    number(&shown(&p, b, 0, 0), 8.);
    number(&shown(&p, b, 0, 1), 3.);
    p.send(Request::Undo(change.record));
    number(&shown(&p, b, 0, 0), 8.);
    number(&shown(&p, b, 0, 1), 2.);
    let change = p.apply(vec![Operation::DeleteLines {
        block: data,
        axis: Axis::Rows,
        at: 0,
        count: 3,
    }]);
    assert_eq!(shown(&p, b, 0, 0).error_kind(), Some(ErrorKind::Ref));
    p.send(Request::Undo(change.record));
    number(&shown(&p, b, 0, 0), 8.);
}

#[test]
fn r209_reference_results_remain_contained_until_explicit_spill() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid(
        "Sheet",
        &[
            (0, 0, "1"),
            (1, 0, "2"),
            (0, 3, "=INDEX(A1:A2,0)"),
            (0, 5, "=SPILL(INDEX(A1:A2,0))"),
        ],
    );
    assert!(matches!(shown(&p, b, 0, 3), Value::Array(_)));
    assert!(shown(&p, b, 1, 3).is_empty());
    number(&shown(&p, b, 1, 5), 2.);
    let at = p.cell(b, 5, 8);
    assert_eq!(evaluate(&mut p, &at, "=D1#").error_kind(), Some(ErrorKind::Ref));
    number(&evaluate(&mut p, &at, "=SUM(INDEX(F1#,0))"), 3.);
}

#[test]
fn r209_reference_calls_pause_and_resume_on_the_normal_machine() {
    let mut s = super::recalc::Sheet::new();
    s.functions = crate::shapes::shaped();
    s.put("D1", "4");
    s.put("D2", "8");
    s.put("D3", "16");
    s.put("D4", "=INDEX(D1:D4,IF(REDUCE(0,SEQUENCE(30),LAMBDA(a,v,a+v))=465,2,3))");
    s.put("E1", "=SUM(D1:INDEX(D1:D4,2))");
    s.doc.calc.steps = Some(3);
    let mut report = s.recalc();
    let mut pauses = 0;
    while !report.done {
        pauses += 1;
        assert!(pauses < 3000, "reference formula failed to finish");
        report = s.doc.continue_run(&s.functions);
    }
    assert!(pauses > 10);
    assert_eq!(s.number("D4"), 8.);
    assert_eq!(s.number("E1"), 12.);
}

#[test]
fn r209_dynamic_reference_discovery_obeys_the_guard_and_stop() {
    let mut s = super::recalc::Sheet::new();
    s.functions = crate::shapes::shaped();
    s.put("A1", "1");
    s.put("D1", "4");
    s.put("D2", "8");
    s.put(
        "B1",
        "=INDEX(D1:D2,IF(REDUCE(0,SEQUENCE(20000),LAMBDA(a,v,a+v))>0,2,1))",
    );
    s.doc.calc.clock = Some(|| {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs_f64()
            * 1000.
    });
    s.doc.calc.guard = Some(0.);
    assert!(s.recalc().held.is_some());
    let report = s.doc.stop_held(&s.functions);
    assert!(report.done);
    let e = s.error("B1");
    assert_eq!(e.kind, ErrorKind::Calc);
    assert_eq!(&*e.reason.as_ref().unwrap().code, "timed_out");
    s.doc.calc.guard = None;
    s.put("D2", "9");
    assert!(s.recalc().done);
    assert_eq!(s.number("B1"), 9.);
}

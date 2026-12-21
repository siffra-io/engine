//! R210/R155: filters are source metadata; skipped values create no value edges.
use super::PushRow;
use super::formula_math::{evaluate, number};
use super::wire::Page;
use crate::filters::{FilterOp, RowFilter};
use crate::*;

fn orders(p: &mut Page, rows: &[(f64, Value)]) -> (BlockId, Address) {
    let block = p.grid("Orders", &[]);
    let key = p.engine.document_mut().keys.intern("data");
    let at = Address::block(block).then(Step::Key(key));
    let mut table = Table::new(&["Shown", "Amount"]).unwrap();
    for (shown, amount) in rows {
        table
            .push_row(vec![Slot::new(Value::number(*shown)), Slot::new(amount.clone())])
            .unwrap();
    }
    p.apply(vec![Operation::SetValue {
        at: at.clone(),
        value: table.into(),
    }]);
    (block, at)
}

fn show(p: &mut Page, at: &Address, wanted: f64) -> Changes {
    p.apply(vec![Operation::SetFilters {
        table: at.clone(),
        filters: vec![RowFilter {
            field: FieldId(0),
            op: FilterOp::Is,
            value: Value::number(wanted),
        }],
    }])
}

fn shown(p: &Page, block: BlockId) -> Value {
    p.engine.document().result(&p.cell(block, 0, 0)).unwrap().value
}

#[test]
fn r210_every_code_skips_filter_hidden_values_even_when_options_say_include_hidden() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let (_, at) = orders(
        &mut p,
        &[
            (1., Value::number(2.)),
            (0., Value::error(ErrorKind::Div0)),
            (1., Value::number(4.)),
            (1., Value::number(4.)),
            (0., Value::text("hidden")),
            (1., Value::number(8.)),
            (1., Value::number(12.)),
        ],
    );
    show(&mut p, &at, 1.);
    let summary = p.grid("Summary", &[(0, 0, "=SUBTOTAL(109,Orders[Amount])")]);
    number(&shown(&p, summary), 30.);
    let output = p.cell(summary, 0, 9);
    let expected = [
        6.,
        5.,
        5.,
        12.,
        2.,
        3072.,
        4.,
        12.8_f64.sqrt(),
        30.,
        16.,
        12.8,
        4.,
        4.,
        8.,
        4.,
        4.,
        4.,
        4.,
        4.,
    ];
    for (index, want) in expected.into_iter().enumerate() {
        let code = index + 1;
        let k = match code {
            14 | 15 | 17 | 19 => ",2",
            16 | 18 => ",0.5",
            _ => "",
        };
        for option in 0..8 {
            let value = evaluate(
                &mut p,
                &output,
                &format!("=AGGREGATE({code},{option},Orders[Amount]{k})"),
            );
            assert!(
                matches!(value,Value::Literal(Literal::Number(n)) if (n-want).abs()<=want.abs()*1e-13),
                "{code}/{option}: {value:?}"
            );
        }
    }
    assert_eq!(
        evaluate(&mut p, &output, "=SUM(Orders[Amount])").error_kind(),
        Some(ErrorKind::Div0)
    );
}

#[test]
fn r210_filter_changes_and_filter_formula_edits_recalculate_totals_with_history() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let source = p.grid("Source", &[(0, 0, "1")]);
    let (_, at) = orders(&mut p, &[(1., Value::number(2.)), (0., Value::number(8.))]);
    p.apply(vec![Operation::SetFormula {
        at: at.clone().then(Step::Field(FieldId(0), 0)),
        text: "=Source!A1".into(),
    }]);
    show(&mut p, &at, 1.);
    let b = p.grid("Summary", &[(0, 0, "=SUBTOTAL(9,Orders[Amount])")]);
    number(&shown(&p, b), 2.);
    let edit = p.apply(vec![Operation::SetValue {
        at: p.cell(source, 0, 0),
        value: Value::number(0.),
    }]);
    number(&shown(&p, b), 0.);
    p.send(Request::Undo(edit.record.clone()));
    number(&shown(&p, b), 2.);
    p.send(Request::Redo(edit.record));
    number(&shown(&p, b), 0.);
    let filter = show(&mut p, &at, 0.);
    number(&shown(&p, b), 10.);
    p.send(Request::Undo(filter.record.clone()));
    number(&shown(&p, b), 0.);
    p.send(Request::Redo(filter.record));
    number(&shown(&p, b), 10.);
}

#[test]
fn r210_hidden_own_value_is_never_read_but_becomes_a_cycle_when_shown() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let (_, at) = orders(&mut p, &[(0., Value::Empty), (1., Value::number(8.))]);
    show(&mut p, &at, 1.);
    let total = at.clone().then(Step::Field(FieldId(1), 0));
    p.apply(vec![Operation::SetFormula {
        at: total.clone(),
        text: "=AGGREGATE(9,4,Orders[Amount])".into(),
    }]);
    number(&p.engine.document().result(&total).unwrap().value, 8.);
    let filter = show(&mut p, &at, 0.);
    assert_eq!(
        p.engine.document().result(&total).unwrap().value.error_kind(),
        Some(ErrorKind::Cycle)
    );
    p.send(Request::Undo(filter.record));
    number(&p.engine.document().result(&total).unwrap().value, 8.);
}

#[test]
fn r210_sparse_spilled_ranges_skip_own_total_before_reading_it() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid(
        "Sheet",
        &[
            (0, 0, "=SPILL({2;4;8})"),
            (3, 0, "=SUBTOTAL(9,A:A)"),
            (0, 2, "=AGGREGATE(9,0,INDEX(A1:A4,0))"),
        ],
    );
    number(&p.engine.document().result(&p.cell(b, 3, 0)).unwrap().value, 14.);
    number(&p.engine.document().result(&p.cell(b, 0, 2)).unwrap().value, 14.);
    p.apply(vec![Operation::SetFormula {
        at: p.cell(b, 0, 0),
        text: "=SPILL({4;8})".into(),
    }]);
    number(&p.engine.document().result(&p.cell(b, 3, 0)).unwrap().value, 12.);
    number(&p.engine.document().result(&p.cell(b, 0, 2)).unwrap().value, 12.);
}

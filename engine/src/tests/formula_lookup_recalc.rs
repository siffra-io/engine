//! R80/R84/R112: production lookups recalculate, undo and spill through bytes.
use super::PushRow;
use super::formula_lookups::{number, value};
use super::wire::Page;
use crate::*;

#[test]
fn r112_real_lookups_recalculate_keys_results_and_undo() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid(
        "Sheet",
        &[
            (0, 0, "1"),
            (1, 0, "2"),
            (2, 0, "3"),
            (0, 1, "10"),
            (1, 1, "20"),
            (2, 1, "30"),
            (0, 5, "2"),
        ],
    );
    let at = page.cell(block, 0, 8);
    for (row, text) in [
        "=XLOOKUP(F1,A1:A3,B1:B3)",
        "=XMATCH(F1,A1:A3)",
        "=MATCH(F1,A1:A3,0)",
        "=VLOOKUP(F1,A1:B3,2,FALSE)",
        "=HLOOKUP(F1,{1,2,3;10,20,30},2,FALSE)",
        "=LOOKUP(F1,A1:A3,B1:B3)",
        "=CHOOSE(F1,10,20,30)",
    ]
    .iter()
    .enumerate()
    {
        page.apply(vec![Operation::SetFormula {
            at: page.cell(block, row as u32, 3),
            text: (*text).into(),
        }]);
    }
    for (row, n) in [20.0, 2.0, 2.0, 20.0, 20.0, 20.0, 20.0].iter().enumerate() {
        number(&mut page, &at, &format!("=D{}", row + 1), *n);
    }
    let edit = page.apply(vec![
        Operation::SetValue {
            at: page.cell(block, 0, 5),
            value: Value::number(3.0),
        },
        Operation::SetValue {
            at: page.cell(block, 2, 1),
            value: Value::number(60.0),
        },
    ]);
    for (row, n) in [60.0, 3.0, 3.0, 60.0, 30.0, 60.0, 30.0].iter().enumerate() {
        number(&mut page, &at, &format!("=D{}", row + 1), *n);
    }
    assert!(matches!(
        page.send(Request::Undo(edit.record.clone())),
        Reply::Undo(Ok(_))
    ));
    number(&mut page, &at, "=D1", 20.0);
    assert!(matches!(page.send(Request::Redo(edit.record)), Reply::Redo(Ok(_))));
    number(&mut page, &at, "=D1", 60.0);
    assert!(value(&mut page, &at, "=E1").is_empty());
}

#[test]
fn r84_rectangular_answers_are_contained_until_spill_and_keep_authored_cycles() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid(
        "Sheet",
        &[
            (0, 0, "1"),
            (1, 0, "2"),
            (0, 1, "10"),
            (1, 1, "20"),
            (0, 2, "100"),
            (1, 2, "200"),
        ],
    );
    let at = page.cell(block, 0, 8);
    page.apply(vec![
        Operation::SetFormula {
            at: page.cell(block, 5, 3),
            text: "=XLOOKUP({1;2},A1:A2,B1:C2)".into(),
        },
        Operation::SetFormula {
            at: page.cell(block, 9, 3),
            text: "=SPILL(XLOOKUP({1;2},A1:A2,B1:C2))".into(),
        },
        Operation::SetFormula {
            at: page.cell(block, 14, 3),
            text: "=IF({TRUE;FALSE},{1,2},{3,4})".into(),
        },
        Operation::SetFormula {
            at: page.cell(block, 19, 3),
            text: "=XLOOKUP(1,A1:A2,B1:B2,D20)".into(),
        },
    ]);
    let Value::Array(result) = value(&mut page, &at, "=D6") else {
        panic!("Array")
    };
    assert_eq!((result.rows(), result.columns()), (2, 2));
    for cell in ["E6", "D7", "E7", "D16", "E15"] {
        assert!(value(&mut page, &at, &format!("={cell}")).is_empty(), "{cell}");
    }
    number(&mut page, &at, "=E10", 100.0);
    number(&mut page, &at, "=D11", 20.0);
    number(&mut page, &at, "=E11", 200.0);
    assert_eq!(value(&mut page, &at, "=D20").error_kind(), Some(ErrorKind::Cycle));
    page.apply(vec![Operation::SetValue {
        at: page.cell(block, 1, 2),
        value: Value::number(900.0),
    }]);
    number(&mut page, &at, "=E11", 900.0);
}

#[test]
fn r170_table_fields_and_sparse_whole_columns_use_positional_reads() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    let mut table = Table::new(&["Code", "Price"]).unwrap();
    for (code, price) in [(1.0, 10.0), (2.0, 20.0)] {
        table
            .push_row(vec![Slot::new(Value::number(code)), Slot::new(Value::number(price))])
            .unwrap();
    }
    let table_id = page.grid("Prices", &[]);
    let data = page.engine.document_mut().keys.intern("data");
    page.apply(vec![Operation::SetProperty {
        at: Address::block(table_id).then(Step::Key(data)),
        slot: Slot::new(table.into()),
    }]);
    number(&mut page, &at, "=XLOOKUP(2,Prices[Code],Prices[Price])", 20.0);
    number(&mut page, &at, "=XMATCH(2,Prices[Code])", 2.0);
    page.apply(vec![
        Operation::SetValue {
            at: page.cell(block, 1_048_575, 0),
            value: Value::number(9.0),
        },
        Operation::SetValue {
            at: page.cell(block, 1_048_575, 1),
            value: Value::number(90.0),
        },
    ]);
    number(&mut page, &at, "=XMATCH(9,A:A)", 1_048_576.0);
    number(&mut page, &at, "=XLOOKUP(9,A:A,B:B)", 90.0);
}

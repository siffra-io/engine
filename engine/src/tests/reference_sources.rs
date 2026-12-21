//! R209: consumers can inspect a stored position before reading its value.
use super::formula_math::evaluate;
use super::wire::Page;
use crate::*;

fn source(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let positions = match call.positions(0)? {
        Ok(p) => p,
        Err(e) => return Ok(e),
    };
    Ok(match positions.source_address(1, 0) {
        Some(at) => Value::text(&format!("{at:?}")),
        None => Value::error(ErrorKind::NotAvailable),
    })
}

#[test]
fn r209_source_addresses_cover_grid_list_array_table_and_returned_references() {
    let mut f = crate::shapes::shaped();
    f.define(
        "TESTSOURCE",
        Definition {
            min: 1,
            max: Some(1),
            params: vec![Param {
                takes: Takes::Reference,
                ..Param::default()
            }],
            body: Some(source),
            ..Definition::default()
        },
    )
    .unwrap();
    let mut p = Page::with_functions(f);
    let grid = p.grid("Sheet", &[(1, 0, "=1/0")]);
    let at = p.cell(grid, 8, 8);
    let data = p.engine.document_mut().keys.intern("data");
    let list = p.grid("Series", &[]);
    let array = p.grid("Matrix", &[]);
    let orders = p.grid("Orders", &[]);
    let mut table = Table::new(&["Name", "Price"]).unwrap();
    for row in 0..3 {
        table
            .insert_row(row, vec![Slot::new(Value::text("Item")), Slot::new(Value::number(1.))])
            .unwrap();
    }
    let field = table.fields()[1].id;
    p.apply(vec![
        Operation::SetValue {
            at: Address::block(list).then(Step::Key(data)),
            value: List::from_slots((0..4).map(|_| Slot::new(Value::number(1.))))
                .unwrap()
                .into(),
        },
        Operation::SetValue {
            at: Address::block(array).then(Step::Key(data)),
            value: Array::new(4, 2).unwrap().into(),
        },
        Operation::SetValue {
            at: Address::block(orders).then(Step::Key(data)),
            value: table.into(),
        },
    ]);
    for (formula, expected) in [
        ("=TESTSOURCE(A1:A3)", p.cell(grid, 1, 0)),
        ("=TESTSOURCE(INDEX(A1:B3,0,2))", p.cell(grid, 1, 1)),
        (
            "=TESTSOURCE(Series[2:4])",
            Address::block(list).then(Step::Key(data)).then(Step::Item(2)),
        ),
        (
            "=TESTSOURCE(Matrix[2:4][1:2])",
            Address::block(array).then(Step::Key(data)).then(Step::Element(2, 0)),
        ),
        (
            "=TESTSOURCE(Orders[Price])",
            Address::block(orders).then(Step::Key(data)).then(Step::Field(field, 1)),
        ),
    ] {
        let value = evaluate(&mut p, &at, formula);
        assert!(
            matches!(value,Value::Literal(Literal::Text(t)) if t.as_ref()==format!("{expected:?}")),
            "{formula}"
        );
    }
    assert_eq!(
        evaluate(&mut p, &at, "=TESTSOURCE({1;2;3})").error_kind(),
        Some(ErrorKind::NotAvailable)
    );
    p.apply(vec![
        Operation::SetValue {
            at: Address::block(list).then(Step::Key(data)),
            value: List::new().into(),
        },
        Operation::SetValue {
            at: Address::block(array).then(Step::Key(data)),
            value: Array::new(0, 2).unwrap().into(),
        },
    ]);
    for (formula, want) in [
        ("=ROWS(Series.data)", 0.),
        ("=COLUMNS(Series.data)", 1.),
        ("=ROWS(Matrix.data)", 0.),
        ("=COLUMNS(Matrix.data)", 2.),
    ] {
        super::formula_math::number(&evaluate(&mut p, &at, formula), want);
    }
    assert!(matches!(evaluate(&mut p,&at,"=TRIMRANGE(Series.data,0,0)"),Value::List(v) if v.is_empty()));
}

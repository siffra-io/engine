//! R43, R44, R80: the graph files a read by the kind of position
//! it names, so a Grid cell, an Array element, a Table cell and a List item
//! at the same row and column are never taken for one another. A Grid
//! reference (`A1`) where the value isn't a Grid is `#REF!`, never a loop.
//! Every case goes through the byte API.

use super::PushRow;
use super::wire::Page;
use crate::array::Array;
use crate::list::List;
use crate::table::FieldId;
use crate::value::Reason;
use crate::*;

fn shown(page: &Page, at: &Address) -> String {
    match page.engine.document().result(at) {
        Ok(computed) => format!("{:?}", computed.value),
        Err(error) => format!("{error:?}"),
    }
}

fn set_formula(page: &mut Page, at: &Address, text: &str) {
    page.apply(vec![Operation::SetFormula {
        at: at.clone(),
        text: text.into(),
    }]);
}

fn set_value(page: &mut Page, at: &Address, n: f64) {
    page.apply(vec![Operation::SetValue {
        at: at.clone(),
        value: Value::number(n),
    }]);
}

/// A block `name` whose `data` holds `value`; answers the `data` address.
fn block(page: &mut Page, name: &str, value: Value) -> Address {
    let new = BlockId::made_by(0);
    let data = page.engine.document_mut().keys.intern("data");
    let changes = page.apply(vec![
        Operation::AddBlock,
        Operation::SetProperty {
            at: Address::block(new).then(Step::Key(data)),
            slot: Slot::new(value),
        },
        Operation::RenameBlock {
            block: new,
            name: name.into(),
        },
    ]);
    let Made::Block(id) = changes.made[0] else { panic!() };
    Address::block(id).then(Step::Key(data))
}

fn orders(page: &mut Page) -> Address {
    let mut table = Table::new(&["Item", "Price"]).unwrap();
    for (item, price) in [(1.0, 2.0), (3.0, 4.0)] {
        table
            .push_row(vec![Slot::new(Value::number(item)), Slot::new(Value::number(price))])
            .unwrap();
    }
    block(page, "Orders", table.into())
}

fn a1_in_table(page: &mut Page, at: &Address, text: &str) {
    let info = match page.ask(Asked::CellInfo(at.clone())) {
        Ok(Answer::CellInfo(info)) => info,
        other => panic!("cell info: {other:?}"),
    };
    let error = info.error.expect("an error");
    assert_eq!(error.kind, ErrorKind::Ref, "{error:?}");
    let mut reason = Reason::new("a1_in_table");
    reason.values = vec![Literal::Text(text.into())];
    assert_eq!(error.reason, Some(reason));
}

#[test]
fn r43_a1_in_the_first_cell_of_a_table_is_ref_not_a_cycle() {
    let mut page = Page::new();
    let data = orders(&mut page);
    // The first field's first row: the position A1 names.
    let first = data.clone().then(Step::Field(FieldId(0), 0));
    set_formula(&mut page, &first, "=A1");
    a1_in_table(&mut page, &first, "A1");
    // B1 names row 1, column 2: the second field's first row.
    let price = data.clone().then(Step::Field(FieldId(1), 0));
    set_formula(&mut page, &price, "=B1");
    a1_in_table(&mut page, &price, "B1");
}

#[test]
fn r43_a_range_over_a_tables_own_cell_is_ref_not_a_cycle() {
    let mut page = Page::new();
    let data = orders(&mut page);
    let price = data.clone().then(Step::Field(FieldId(1), 0));
    set_formula(&mut page, &price, "=TESTSUM(A1:B2)");
    a1_in_table(&mut page, &price, "A1:B2");
}

#[test]
fn r80_a_table_cell_isnt_read_by_a1_at_its_position() {
    // A1 in a Table reads nothing there: the graph must not list it as a
    // reader of the Table cell at row 1 of field 0.
    let mut page = Page::new();
    let data = orders(&mut page);
    let price = data.clone().then(Step::Field(FieldId(1), 1));
    set_formula(&mut page, &price, "=A1");
    let doc = page.engine.document();
    let me = doc.calc.graph.id(&crate::graph::Dependent::Formula(price.clone()));
    let mut readers = Vec::new();
    doc.calc
        .graph
        .dependents(&data.clone().then(Step::Field(FieldId(0), 0)), &mut readers);
    assert!(me.is_some_and(|me| !readers.contains(&me)), "{readers:?}");
}

#[test]
fn r44_a1_in_a_list_or_an_array_is_ref_not_a_cycle() {
    let mut page = Page::new();
    let list = List::from_slots([1.0, 2.0].map(|n| Slot::new(Value::number(n)))).unwrap();
    let series = block(&mut page, "Series", list.into());
    let item = series.clone().then(Step::Item(0));
    set_formula(&mut page, &item, "=A1");
    assert!(shown(&page, &item).contains("kind: Ref"), "{}", shown(&page, &item));
    let array = Array::from_rows(vec![
        vec![Slot::new(Value::number(1.0)), Slot::new(Value::number(2.0))],
        vec![Slot::new(Value::number(3.0)), Slot::new(Value::number(4.0))],
    ])
    .unwrap();
    let prices = block(&mut page, "Prices", array.into());
    let element = prices.clone().then(Step::Element(0, 0));
    set_formula(&mut page, &element, "=A1");
    assert!(
        shown(&page, &element).contains("kind: Ref"),
        "{}",
        shown(&page, &element)
    );
}

#[test]
fn r80_rows_of_an_array_wake_on_any_column() {
    // `Prices[1:2]` reads whole rows of an Array: an edit in its second
    // column is a change to what it reads.
    let mut page = Page::new();
    let array = Array::from_rows(vec![
        vec![Slot::new(Value::number(1.0)), Slot::new(Value::number(2.0))],
        vec![Slot::new(Value::number(3.0)), Slot::new(Value::number(4.0))],
    ])
    .unwrap();
    let prices = block(&mut page, "Prices", array.into());
    let sheet = page.grid("Sheet", &[(0, 0, "=TESTSUM(Prices[1:2])")]);
    let a1 = page.cell(sheet, 0, 0);
    assert_eq!(shown(&page, &a1), format!("{:?}", Value::number(10.0)));
    set_value(&mut page, &prices.then(Step::Element(1, 1)), 40.0);
    assert_eq!(shown(&page, &a1), format!("{:?}", Value::number(46.0)));
}

#[test]
fn r80_a_grid_read_still_follows_the_value_when_it_becomes_a_grid() {
    // A property reading `Orders.data` A1 by position: while data is a
    // Table it is #REF!; once data is a Grid, an edit of A1 reaches it.
    let mut page = Page::new();
    let data = orders(&mut page);
    let total = Address {
        root: data.root,
        path: vec![],
    }
    .then(Step::Key(page.engine.document_mut().keys.intern("total")));
    page.apply(vec![Operation::SetProperty {
        at: total.clone(),
        slot: Slot::new(Value::Empty),
    }]);
    set_formula(&mut page, &total, "=A1*2");
    assert!(shown(&page, &total).contains("kind: Ref"), "{}", shown(&page, &total));
    page.apply(vec![Operation::SetProperty {
        at: data.clone(),
        slot: Slot::new(Grid::new().into()),
    }]);
    set_value(&mut page, &data.clone().then(Step::Cell(0, 0)), 5.0);
    assert_eq!(shown(&page, &total), format!("{:?}", Value::number(10.0)));
}

//! A formula inside a List, an Array, an Object or a Table that
//! reads a sibling slot of the same value reads it, and only a read of
//! itself, or of the whole value it sits in, is a cycle (R80, R83).

use super::wire::{Page, formula_text};
use crate::array::Array;
use crate::list::List;
use crate::*;

fn property(page: &mut Page, block: BlockId, name: &str) -> Address {
    let key = page.engine.document_mut().keys.intern(name);
    Address::block(block).then(Step::Key(key))
}

fn block(page: &mut Page, name: &str, value: Value) -> BlockId {
    let made = BlockId::made_by(0);
    let data = property(page, made, "data");
    let changes = page.apply(vec![
        Operation::AddBlock,
        Operation::RenameBlock {
            block: made,
            name: name.into(),
        },
        Operation::SetProperty {
            at: data,
            slot: Slot::new(value),
        },
    ]);
    let Made::Block(id) = changes.made[0] else {
        panic!("made {:?}", changes.made)
    };
    id
}

fn result(page: &Page, at: &Address) -> Value {
    page.engine.document().result(at).expect("a result").value
}

fn n(x: f64) -> Slot {
    Slot::new(Value::number(x))
}

fn number(page: &Page, at: &Address) -> f64 {
    match result(page, at) {
        Value::Literal(Literal::Number(n)) => n,
        other => panic!("{at:?}: {other:?}"),
    }
}

fn cycle(page: &Page, at: &Address) -> bool {
    matches!(result(page, at), Value::Error(error) if error.kind == ErrorKind::Cycle)
}

fn text(page: &mut Page, at: &Address) -> String {
    match page.ask(Asked::CellInfo(at.clone())) {
        Ok(Answer::CellInfo(info)) => info.formula.expect("a formula"),
        other => panic!("cell info: {other:?}"),
    }
}

/// Months: 1, 120, then two formulas reading item 2, sent inside the List.
fn months(page: &mut Page) -> (BlockId, Address) {
    let list = List::from_slots([
        n(1.0),
        n(120.0),
        formula_text("=Months[2]*2"),
        formula_text("=this.data[2]*3"),
    ])
    .unwrap();
    let months = block(page, "Months", Value::from(list));
    let data = property(page, months, "data");
    (months, data)
}

#[test]
fn a_list_item_reads_a_sibling_item() {
    let mut page = Page::new();
    let (_, data) = months(&mut page);
    let (third, fourth) = (data.clone().then(Step::Item(2)), data.clone().then(Step::Item(3)));
    assert_eq!(number(&page, &third), 240.0);
    assert_eq!(number(&page, &fourth), 360.0);
    // Written back as they were typed.
    assert_eq!(text(&mut page, &third), "=Months[2]*2");
    // `this.data[2]` is written the short way, as `January[2]` is (R41).
    assert_eq!(text(&mut page, &fourth), "=this[2]*3");
    // Changing item 2 updates both.
    page.apply(vec![Operation::SetValue {
        at: data.clone().then(Step::Item(1)),
        value: Value::number(10.0),
    }]);
    assert_eq!(number(&page, &third), 20.0);
    assert_eq!(number(&page, &fourth), 30.0);
    // A formula reading a sibling formula.
    page.apply(vec![Operation::SetFormula {
        at: data.clone().then(Step::Item(0)),
        text: "=Months[3]+1".into(),
    }]);
    assert_eq!(number(&page, &data.then(Step::Item(0))), 21.0);
}

#[test]
fn an_array_element_reads_a_sibling_element() {
    let mut page = Page::new();
    let array = Array::from_rows(vec![
        vec![n(5.0), formula_text("=Grid1[1][1]*2")],
        vec![formula_text("=this.data[1][2]+1"), n(0.0)],
    ])
    .unwrap();
    let grid = block(&mut page, "Grid1", Value::from(array));
    let data = property(&mut page, grid, "data");
    assert_eq!(number(&page, &data.clone().then(Step::Element(0, 1))), 10.0);
    assert_eq!(number(&page, &data.clone().then(Step::Element(1, 0))), 11.0);
    page.apply(vec![Operation::SetValue {
        at: data.clone().then(Step::Element(0, 0)),
        value: Value::number(1.0),
    }]);
    assert_eq!(number(&page, &data.then(Step::Element(1, 0))), 3.0);
}

#[test]
fn a_table_cell_reads_another_field_and_an_object_entry_a_sibling() {
    let mut page = Page::new();
    let mut table = Table::new(&["Qty", "Twice"]).unwrap();
    table
        .insert_row(0, vec![n(3.0), formula_text("=Orders[Qty][1]*2")])
        .unwrap();
    let orders = block(&mut page, "Orders", Value::from(table));
    let data = property(&mut page, orders, "data");
    let Some(Value::Table(stored)) = page
        .engine
        .document()
        .block(orders)
        .unwrap()
        .get("data")
        .unwrap()
        .value()
    else {
        panic!("table")
    };
    let (qty, twice) = (stored.fields()[0].id, stored.fields()[1].id);
    let cell = data.clone().then(Step::Field(twice, 0));
    assert_eq!(number(&page, &cell), 6.0);
    page.apply(vec![Operation::SetValue {
        at: data.then(Step::Field(qty, 0)),
        value: Value::number(4.0),
    }]);
    assert_eq!(number(&page, &cell), 8.0);
    // Rows added later read their own row's sibling too.
    let table = property(&mut page, orders, "data");
    page.apply(vec![Operation::InsertRows {
        table,
        at: 1,
        rows: vec![vec![n(7.0), formula_text("=Orders[Qty][2]*2")]],
    }]);
    let added = property(&mut page, orders, "data").then(Step::Field(twice, 1));
    assert_eq!(number(&page, &added), 14.0);
    // Object entries were never affected: keys are typed when compiled.
    let mut object = Object::new();
    object.set("a", n(4.0)).unwrap();
    object.set("b", formula_text("=Thing.data.a*2")).unwrap();
    let thing = block(&mut page, "Thing", Value::from(object));
    let b = page.engine.document_mut().keys.intern("b");
    let b = property(&mut page, thing, "data").then(Step::Key(b));
    assert_eq!(number(&page, &b), 8.0);
}

#[test]
fn a_true_self_read_is_still_a_cycle() {
    let mut page = Page::new();
    let list = List::from_slots([n(1.0), formula_text("=Loop[2]+1"), formula_text("=TESTSUM(this.data)")]).unwrap();
    let looped = block(&mut page, "Loop", Value::from(list));
    let data = property(&mut page, looped, "data");
    // Item 2 reads itself; item 3 reads the whole List it is in.
    assert!(cycle(&page, &data.clone().then(Step::Item(1))));
    assert!(cycle(&page, &data.clone().then(Step::Item(2))));
    assert_eq!(number(&page, &data.then(Step::Item(0))), 1.0);
}

#[test]
fn a_named_value_reads_its_own_items() {
    let mut page = Page::new();
    let list = List::from_slots([n(2.0), formula_text("=Weights[1]*5")]).unwrap();
    let changes = page.apply(vec![Operation::AddName {
        name: "Weights".into(),
        content: Named::Value(Slot::new(Value::from(list))),
    }]);
    let Made::Name(id) = changes.made[0] else { panic!() };
    assert_eq!(number(&page, &Address::name(id).then(Step::Item(1))), 10.0);
}

#[test]
fn undo_and_redo_the_list() {
    let mut page = Page::new();
    let start = super::fingerprint::fingerprint(page.engine.document_mut());
    let list = List::from_slots([n(1.0), n(120.0), formula_text("=Months[2]*2")]).unwrap();
    let made = BlockId::made_by(0);
    let data = property(&mut page, made, "data");
    let changes = page.apply(vec![
        Operation::AddBlock,
        Operation::RenameBlock {
            block: made,
            name: "Months".into(),
        },
        Operation::SetProperty {
            at: data,
            slot: Slot::new(Value::from(list)),
        },
    ]);
    let Made::Block(months) = changes.made[0] else { panic!() };
    let third = property(&mut page, months, "data").then(Step::Item(2));
    assert_eq!(number(&page, &third), 240.0);
    let after = super::fingerprint::fingerprint(page.engine.document_mut());
    assert!(matches!(
        page.send(Request::Undo(changes.record.clone())),
        Reply::Undo(Ok(_))
    ));
    assert_eq!(super::fingerprint::fingerprint(page.engine.document_mut()), start);
    assert!(matches!(page.send(Request::Redo(changes.record)), Reply::Redo(Ok(_))));
    assert_eq!(super::fingerprint::fingerprint(page.engine.document_mut()), after);
    assert_eq!(number(&page, &third), 240.0);
}

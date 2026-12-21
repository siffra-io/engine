//! R143, R144: everything inside `[ ]` is the field
//! name, read and written without quotes; the quoted form still reads. Every
//! case goes through the byte API.

use super::PushRow;
use super::wire::Page;
use crate::*;

/// Orders (Item, Unit price, Qty, 2023, Bob's %, Price]USD: Pen 2.5 3 30 300
/// 3000, Pad 4 5 50 500 5000), and an empty Sheet.
fn example() -> (Page, BlockId) {
    let mut page = Page::new();
    let mut table = Table::new(&["Item", "Unit price", "Qty", "2023", "Bob's %", "Price]USD"]).unwrap();
    for (item, price, qty) in [("Pen", 2.5, 3.0), ("Pad", 4.0, 5.0)] {
        table
            .push_row(vec![
                Slot::new(Value::text(item)),
                Slot::new(Value::number(price)),
                Slot::new(Value::number(qty)),
                Slot::new(Value::number(qty * 10.0)),
                Slot::new(Value::number(qty * 100.0)),
                Slot::new(Value::number(qty * 1000.0)),
            ])
            .unwrap();
    }
    let new = BlockId::made_by(0);
    let data = page.engine.document_mut().keys.intern("data");
    page.apply(vec![
        Operation::AddBlock,
        Operation::SetProperty {
            at: Address::block(new).then(Step::Key(data)),
            slot: Slot::new(table.into()),
        },
        Operation::RenameBlock {
            block: new,
            name: "Orders".into(),
        },
    ]);
    let sheet = page.grid("Sheet", &[]);
    (page, sheet)
}

fn put(page: &mut Page, at: &Address, text: &str) -> Result<(), EngineError> {
    let operation = Operation::SetFormula {
        at: at.clone(),
        text: text.into(),
    };
    match page.send(Request::Apply(Transaction::new(vec![operation]))) {
        Reply::Apply(Ok(_)) => Ok(()),
        Reply::Apply(Err(error)) => Err(error),
        other => panic!("{other:?}"),
    }
}

fn shown(page: &Page, at: &Address) -> String {
    match page.engine.document().result(at) {
        Ok(computed) => format!("{:?}", computed.value),
        Err(error) => format!("{error:?}"),
    }
}

fn text(page: &mut Page, at: &Address) -> String {
    match page.ask(Asked::CellInfo(at.clone())) {
        Ok(Answer::CellInfo(info)) => info.formula.expect("a formula"),
        other => panic!("cell info: {other:?}"),
    }
}

#[test]
fn r143_a_field_name_with_a_space_reads_without_quotes() {
    let (mut page, sheet) = example();
    let a1 = page.cell(sheet, 0, 0);
    put(&mut page, &a1, "=Orders[Unit price][2]").unwrap();
    assert_eq!(shown(&page, &a1), format!("{:?}", Value::number(4.0)));
    let a2 = page.cell(sheet, 1, 0);
    put(&mut page, &a2, "=TESTSUM(Orders[Unit price])").unwrap();
    assert_eq!(shown(&page, &a2), format!("{:?}", Value::number(6.5)));
    // Names compare without case (R25), spaces included.
    let a3 = page.cell(sheet, 2, 0);
    put(&mut page, &a3, "=Orders[UNIT PRICE][1]").unwrap();
    assert_eq!(shown(&page, &a3), format!("{:?}", Value::number(2.5)));
}

fn number(n: f64) -> String {
    format!("{:?}", Value::number(n))
}

#[test]
fn r144_a_field_name_is_written_without_quotes() {
    let (mut page, sheet) = example();
    let a1 = page.cell(sheet, 0, 0);
    for (typed, written, value) in [
        ("=Orders[Unit price][1]", "=Orders[Unit price][1]", 2.5),
        ("=Orders['Unit price'][1]", "=Orders[Unit price][1]", 2.5),
        ("=Orders[Bob's %][2]", "=Orders[Bob's %][2]", 500.0),
        ("=Orders[2023][1]", "=Orders[2023][1]", 30.0),
        ("=TESTSUM(Orders[2023])", "=TESTSUM(Orders[2023])", 80.0),
        (
            "=TESTSUM(Orders[Unit price][1:2])",
            "=TESTSUM(Orders[Unit price][1:2])",
            6.5,
        ),
    ] {
        put(&mut page, &a1, typed).unwrap_or_else(|e| panic!("{typed}: {e:?}"));
        assert_eq!(text(&mut page, &a1), written, "{typed}");
        assert_eq!(shown(&page, &a1), number(value), "{typed}");
    }
}

#[test]
fn r143_a_name_with_a_bracket_or_a_leading_quote_keeps_the_quoted_form() {
    let (mut page, sheet) = example();
    let a1 = page.cell(sheet, 0, 0);
    put(&mut page, &a1, "=Orders['Price]USD'][2]").unwrap();
    assert_eq!(text(&mut page, &a1), "=Orders['Price]USD'][2]");
    assert_eq!(shown(&page, &a1), number(5000.0));
    // Without quotes the name ends at the first `]`.
    assert_eq!(
        put(&mut page, &a1, "=Orders[Price]USD][2]"),
        Err(EngineError::MissingField)
    );
}

#[test]
fn r143_a_space_at_either_end_is_part_of_the_name() {
    // R25: no field has a space at either end, so `[ Qty]` names a field the
    // Table doesn't have.
    let (mut page, sheet) = example();
    let a1 = page.cell(sheet, 0, 0);
    for typed in ["=Orders[ Qty][1]", "=Orders[Qty ][1]", "=Orders[Unit cost][1]"] {
        assert_eq!(put(&mut page, &a1, typed), Err(EngineError::MissingField), "{typed}");
    }
}

#[test]
fn r143_on_a_list_or_an_array_digits_are_still_a_position() {
    let (mut page, sheet) = example();
    let new = BlockId::made_by(0);
    let data = page.engine.document_mut().keys.intern("data");
    let list = crate::list::List::from_slots([5.0, 6.0].map(|n| Slot::new(Value::number(n)))).unwrap();
    page.apply(vec![
        Operation::AddBlock,
        Operation::SetProperty {
            at: Address::block(new).then(Step::Key(data)),
            slot: Slot::new(list.into()),
        },
        Operation::RenameBlock {
            block: new,
            name: "Series".into(),
        },
    ]);
    let a1 = page.cell(sheet, 0, 0);
    put(&mut page, &a1, "=Series[2]").unwrap();
    assert_eq!(shown(&page, &a1), number(6.0));
    assert_eq!(
        put(&mut page, &a1, "=Series[Unit price]"),
        Err(EngineError::InvalidReference)
    );
}

#[test]
fn r143_digits_stored_before_the_name_binds_read_the_field_once_it_is_a_table() {
    let mut page = Page::new();
    let sheet = page.grid("Sheet", &[(0, 0, "=Later[2023][2]"), (1, 0, "=Later[007][2]")]);
    let (a1, a2) = (page.cell(sheet, 0, 0), page.cell(sheet, 1, 0));
    assert!(shown(&page, &a1).contains("kind: Name"), "{}", shown(&page, &a1));
    let mut table = Table::new(&["2023", "007"]).unwrap();
    for n in [1.0, 2.0] {
        table
            .push_row(vec![Slot::new(Value::number(n)), Slot::new(Value::number(n * 7.0))])
            .unwrap();
    }
    let new = BlockId::made_by(0);
    let data = page.engine.document_mut().keys.intern("data");
    page.apply(vec![
        Operation::AddBlock,
        Operation::SetProperty {
            at: Address::block(new).then(Step::Key(data)),
            slot: Slot::new(table.into()),
        },
        Operation::RenameBlock {
            block: new,
            name: "Later".into(),
        },
    ]);
    assert_eq!(shown(&page, &a1), number(2.0));
    assert_eq!(text(&mut page, &a1), "=Later[2023][2]");
    // A leading zero is never a position: `[007]` names the field `007`.
    assert_eq!(shown(&page, &a2), number(14.0));
    assert_eq!(text(&mut page, &a2), "=Later[007][2]");
}

#[test]
fn r143_digits_kept_as_a_position_read_the_field_once_the_value_is_a_table() {
    // Typed before Soon exists; Soon's data is a Grid when the name binds,
    // so `[2023][2]` can't be read as R41 text there and is kept as written.
    // Once data is a Table,
    // its first bracket is a field.
    let mut page = Page::new();
    let sheet = page.grid("Sheet", &[(0, 0, "=Soon[2023][2]")]);
    let soon = page.grid("Soon", &[]);
    let a1 = page.cell(sheet, 0, 0);
    assert!(shown(&page, &a1).contains("kind: Ref"), "{}", shown(&page, &a1));
    let mut table = Table::new(&["2023"]).unwrap();
    for n in [1.0, 2.0] {
        table.push_row(vec![Slot::new(Value::number(n))]).unwrap();
    }
    let data = page.engine.document_mut().keys.intern("data");
    page.apply(vec![Operation::SetProperty {
        at: Address::block(soon).then(Step::Key(data)),
        slot: Slot::new(table.into()),
    }]);
    assert_eq!(shown(&page, &a1), number(2.0));
}

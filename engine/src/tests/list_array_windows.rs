//! R139: windows over List and Array blocks, and a container's size in a
//! window. Every case goes through the byte API.

use super::wire::Page;
use crate::array::Array;
use crate::list::List;
use crate::wire::bytes::{ByteReader, ByteWriter};
use crate::wire::codes::{ANSWER, flag, kind, lane};
use crate::wire::outline::data;
use crate::wire::window::{Drawn, Window, read_window, write_window};
use crate::*;

fn property(page: &mut Page, block: BlockId, name: &str) -> Address {
    let key = page.engine.document_mut().keys.intern(name);
    Address::block(block).then(Step::Key(key))
}

/// A block named `name` whose `data` holds `value`.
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

/// A look and a validation ("a whole number at most 100"), for the lanes.
fn style_and_rule(page: &mut Page) -> (StyleId, ValidationId) {
    let mut fill = Object::new();
    fill.set("color", Slot::new(Value::text("yellow"))).unwrap();
    let mut rule = Object::new();
    for (key, value) in [("allow", Value::text("whole")), ("op", Value::text("at_most"))] {
        rule.set(key, Slot::new(value)).unwrap();
    }
    rule.set("value", Slot::new(Value::number(100.0))).unwrap();
    let made = page
        .apply(vec![
            Operation::AddStyle {
                look: LookParts {
                    fill: Some(fill),
                    ..LookParts::default()
                },
            },
            Operation::AddValidation { object: rule },
        ])
        .made;
    let [Made::Style(style), Made::Validation(rule)] = made[..] else {
        panic!("made {made:?}")
    };
    (style, rule)
}

fn formula(text: &str) -> Slot {
    super::wire::formula_text(text)
}

fn window(page: &mut Page, block: BlockId, rows: (u32, u32), columns: (u32, u32)) -> Result<Window, EngineError> {
    match page.ask(Asked::Window(crate::wire::request::WindowAsk {
        block,
        rows,
        columns,
        lanes: lane::ALL,
    })) {
        Ok(Answer::Window(window)) => Ok(window),
        Ok(other) => panic!("window: {other:?}"),
        Err(error) => Err(error),
    }
}

/// Months from the proposal: "Jan", 120, a formula, an Empty item, and
/// "Total" with a style and a validation.
fn months(page: &mut Page) -> (BlockId, BlockId, StyleId, ValidationId) {
    let summary = page.grid("Summary", &[(0, 0, "120")]);
    let (style, rule) = style_and_rule(page);
    let list = List::from_slots([
        Slot::new(Value::text("Jan")),
        Slot::new(Value::number(120.0)),
        formula("=Summary!A1*2"),
        Slot::new(Value::Empty),
        Slot::new(Value::text("Total")),
    ])
    .unwrap();
    let months = block(page, "Months", Value::from(list));
    // A value on the wire carries no ids inside it (R111): an item's style
    // and validation are set on its address, as the app does.
    let total = property(page, months, "data").then(Step::Item(4));
    page.apply(vec![
        Operation::SetStyle {
            at: total.clone(),
            style: Some(style),
        },
        Operation::SetValidation {
            at: total,
            validation: Some(rule),
        },
    ]);
    (months, summary, style, rule)
}

#[test]
fn r139_a_list_is_one_column_and_item_n_is_row_n() {
    let mut page = Page::new();
    let (months, summary, style, rule) = months(&mut page);
    let window = window(&mut page, months, (0, 39), (0, 0)).unwrap();
    assert_eq!((window.rows, window.columns), (5, 1));
    assert!(window.row_sizes.is_empty() && window.column_sizes.is_empty() && window.fields.is_empty());
    // Item 4 is Empty with nothing of its own, so it isn't sent.
    assert_eq!(window.positions, [0, 1, 2, 4]);
    assert_eq!(
        window.values,
        [
            Drawn::Text("Jan".into()),
            Drawn::Number(120.0),
            Drawn::Number(240.0),
            Drawn::Text("Total".into())
        ]
    );
    assert_eq!(window.styles.unwrap(), [0, 0, 0, style.0]);
    // "Total" isn't a whole number at most 100.
    assert_eq!(window.flags.unwrap(), [0, 0, flag::FORMULA, flag::FAILS_VALIDATION]);
    assert_eq!(window.validations.unwrap(), [0, 0, 0, rule.0]);
    // A formula item follows what it reads.
    let a1 = page.cell(summary, 0, 0);
    page.apply(vec![Operation::SetValue {
        at: a1,
        value: Value::number(5.0),
    }]);
    let again = self::window(&mut page, months, (0, 39), (0, 0)).unwrap();
    assert_eq!(again.values[2], Drawn::Number(10.0));
}

#[test]
fn r139_a_window_past_the_edge_is_cut_to_it() {
    let mut page = Page::new();
    let (months, ..) = months(&mut page);
    // Items 3 and 4 of a window from item 3: positions count from it.
    let middle = window(&mut page, months, (2, 3), (0, 0)).unwrap();
    assert_eq!(middle.positions, [0]);
    assert_eq!((middle.rows, middle.columns), (5, 1));
    // Past the last item, and past the one column: nothing, but the size.
    let below = window(&mut page, months, (10, 20), (0, 0)).unwrap();
    assert!(below.positions.is_empty());
    assert_eq!((below.rows, below.columns), (5, 1));
    let right = window(&mut page, months, (0, 39), (1, 5)).unwrap();
    assert!(right.positions.is_empty());
    // The cap on a window's cells still holds.
    assert_eq!(
        window(&mut page, months, (0, 1 << 20), (0, 1)).unwrap_err(),
        EngineError::OutOfRange
    );
}

#[test]
fn r139_an_array_is_its_rows_and_columns_with_line_styles() {
    let mut page = Page::new();
    let (style, _) = style_and_rule(&mut page);
    let rows = vec![
        vec![Slot::new(Value::number(10.0)), Slot::new(Value::number(20.0))],
        vec![Slot::new(Value::Empty), formula("=TESTSEQ(3)")],
        vec![Slot::new(Value::Empty), Slot::new(Value::Empty)],
    ];
    let prices = block(&mut page, "Prices", Value::from(Array::from_rows(rows).unwrap()));
    let data = property(&mut page, prices, "data");
    page.apply(vec![Operation::SetLineStyle {
        at: data,
        axis: Axis::Rows,
        line: 2,
        style: Some(style),
    }]);
    let window = window(&mut page, prices, (0, 39), (0, 7)).unwrap();
    assert_eq!((window.rows, window.columns), (3, 2));
    assert!(window.row_sizes.is_empty() && window.column_sizes.is_empty());
    // Positions count across the 8 columns asked, as a Grid's do; the styled
    // row fills only the Array's 2 columns.
    assert_eq!(window.positions, [0, 1, 9, 16, 17]);
    assert_eq!(
        window.values,
        [
            Drawn::Number(10.0),
            Drawn::Number(20.0),
            // A formula returning a List keeps it, and doesn't spill (R84).
            Drawn::Container(kind::LIST, 3, 1),
            Drawn::Empty,
            Drawn::Empty
        ]
    );
    assert_eq!(window.styles.unwrap(), [0, 0, 0, style.0, style.0]);
    assert_eq!(window.flags.unwrap(), [0, 0, flag::FORMULA, 0, 0]);
    // A window that starts inside it.
    let corner = self::window(&mut page, prices, (1, 1), (1, 1)).unwrap();
    assert_eq!(corner.positions, [0]);
    assert_eq!(corner.values, [Drawn::Container(kind::LIST, 3, 1)]);
}

#[test]
fn r139_an_array_column_style_and_an_elements_own_style() {
    let mut page = Page::new();
    let (style, _) = style_and_rule(&mut page);
    let (other, _) = {
        let mut fill = Object::new();
        fill.set("color", Slot::new(Value::text("blue"))).unwrap();
        let made = page
            .apply(vec![Operation::AddStyle {
                look: LookParts {
                    fill: Some(fill),
                    ..LookParts::default()
                },
            }])
            .made;
        let [Made::Style(other)] = made[..] else { panic!() };
        (other, ())
    };
    let rows = vec![
        vec![Slot::new(Value::number(1.0)), Slot::new(Value::Empty)],
        vec![Slot::new(Value::Empty), Slot::new(Value::Empty)],
    ];
    let grid = block(&mut page, "Grid2", Value::from(Array::from_rows(rows).unwrap()));
    let data = property(&mut page, grid, "data");
    page.apply(vec![
        Operation::SetLineStyle {
            at: data.clone(),
            axis: Axis::Columns,
            line: 0,
            style: Some(style),
        },
        Operation::SetStyle {
            at: data.then(Step::Element(0, 0)),
            style: Some(other),
        },
    ]);
    let window = window(&mut page, grid, (0, 1), (0, 1)).unwrap();
    assert_eq!(window.positions, [0, 2]);
    // The element's own style wins over its column's (R63).
    assert_eq!(window.styles.unwrap(), [other.0, style.0]);
}

#[test]
fn r139_every_lane_applies_comments_and_failed_validation() {
    let mut page = Page::new();
    let (months, ..) = months(&mut page);
    let item = |n: u32| {
        let data = page.engine.document().keys().id("data").unwrap();
        Address::block(months).then(Step::Key(data)).then(Step::Item(n))
    };
    let (empty_item, total) = (item(3), item(4));
    let mut message = Object::new();
    for (key, value) in [
        ("content", "why empty?"),
        ("person", "Siffra"),
        ("timestamp", "2026-11-06"),
    ] {
        message.set(key, Slot::new(Value::text(value))).unwrap();
    }
    page.apply(vec![
        // A comment makes an Empty item filled.
        Operation::AddComment {
            anchor: empty_item,
            message,
        },
        // 90 keeps "a whole number at most 100".
        Operation::SetValue {
            at: total,
            value: Value::number(90.0),
        },
    ]);
    let window = window(&mut page, months, (0, 39), (0, 0)).unwrap();
    assert_eq!(window.positions, [0, 1, 2, 3, 4]);
    let flags = window.flags.unwrap();
    assert_eq!(flags[3], flag::HAS_COMMENT);
    assert_eq!(flags[4], 0);
    assert_eq!(flags.iter().filter(|&&f| f & flag::UNDER_SPILL != 0).count(), 0);
}

#[test]
fn r139_a_container_in_a_window_sends_its_size() {
    let mut page = Page::new();
    let mut object = Object::new();
    for key in ["a", "b", "c"] {
        object.set(key, Slot::new(Value::number(1.0))).unwrap();
    }
    let mut table = Table::new(&["Name", "Qty"]).unwrap();
    for _ in 0..4 {
        table
            .insert_row(0, vec![Slot::new(Value::text("x")), Slot::new(Value::number(1.0))])
            .unwrap();
    }
    let sheet = page.grid("Sheet", &[(0, 0, "=TESTSEQ(5)")]);
    page.apply(vec![
        Operation::SetValue {
            at: page.cell(sheet, 0, 1),
            value: Value::from(object),
        },
        Operation::SetValue {
            at: page.cell(sheet, 0, 2),
            value: Value::from(Array::new(2, 3).unwrap()),
        },
        Operation::SetValue {
            at: page.cell(sheet, 0, 3),
            value: Value::from(table),
        },
    ]);
    let window = window(&mut page, sheet, (0, 0), (0, 3)).unwrap();
    assert_eq!(
        window.values,
        [
            Drawn::Container(kind::LIST, 5, 1),
            Drawn::Container(kind::OBJECT, 3, 1),
            Drawn::Container(kind::ARRAY, 2, 3),
            Drawn::Container(kind::TABLE, 4, 2),
        ]
    );
}

#[test]
fn r139_a_containers_seat_is_two_raw_u32s_rows_first() {
    // Sizes whose bits, read as an f64, are a NaN: they come back exactly.
    let window = Window {
        rows: 1,
        columns: 1,
        positions: vec![0],
        values: vec![Drawn::Container(kind::LIST, 7, 0x7FF8_0001)],
        ..Window::default()
    };
    let mut w = ByteWriter::new();
    let mut keys = crate::address::Keys::default();
    write_window(&mut w, &window, &keys).unwrap();
    let bytes = w.finish(ANSWER, 1).unwrap();
    // The values lane is one 8-byte line, before the count of reasons
    // rows, then columns.
    let seat = [7, 0, 0, 0, 0x01, 0x00, 0xF8, 0x7F];
    let at = bytes.windows(8).position(|line| line == seat).expect("the seat");
    assert_eq!(at % 8, 0);
    let (_, mut r) = ByteReader::open(&bytes).unwrap();
    let back = read_window(&mut r, &mut crate::wire::references::KeyTable::Grow(&mut keys)).unwrap();
    assert_eq!(back.values, window.values);
}

#[test]
fn r139_a_window_over_any_other_value_answers_invalid_reference() {
    let mut page = Page::new();
    let mut object = Object::new();
    object.set("a", Slot::new(Value::number(1.0))).unwrap();
    for (name, value) in [
        ("Number", Value::number(5.0)),
        ("Words", Value::text("hi")),
        ("Thing", Value::from(object)),
    ] {
        let block = block(&mut page, name, value);
        assert_eq!(
            window(&mut page, block, (0, 9), (0, 9)).unwrap_err(),
            EngineError::InvalidReference,
            "{name}"
        );
    }
    // A block with no data at all answers as before.
    let changes = page.apply(vec![Operation::AddBlock]);
    let Made::Block(empty) = changes.made[0] else { panic!() };
    assert_eq!(
        window(&mut page, empty, (0, 9), (0, 9)).unwrap_err(),
        EngineError::MissingProperty
    );
}

#[test]
fn r139_the_outline_sends_list_and_array_kinds() {
    let mut page = Page::new();
    let (months, ..) = months(&mut page);
    let prices = block(&mut page, "Prices", Value::from(Array::new(3, 2).unwrap()));
    let column = block(&mut page, "Column", Value::from(Array::new(4, 1).unwrap()));
    let number = block(&mut page, "Number", Value::number(5.0));
    let Ok(Answer::Outline(outline)) = page.ask(Asked::Outline) else {
        panic!("outline")
    };
    let seen = |id| {
        let block = outline.blocks.iter().find(|block| block.id == id).unwrap();
        (block.data, block.rows, block.columns)
    };
    assert_eq!(seen(months), (data::LIST, 5, 1));
    assert_eq!(seen(prices), (data::ARRAY, 3, 2));
    // A one-column Array is still told apart from a List.
    assert_eq!(seen(column), (data::ARRAY, 4, 1));
    assert_eq!(seen(number), (data::OTHER, 1, 1));
}

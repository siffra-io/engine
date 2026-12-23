//! R40–R46, R50, R87, R13: addresses, display text and named items.

use super::{AddressOf, PushRow, RemoveProperty};
use crate::address::{column_letters, column_position};
use crate::document::{DATA, LAYOUT, NAME};
use crate::names::Owner;
use crate::*;

fn number(n: f64) -> Slot {
    Slot::new(Value::number(n))
}

fn text(t: &str) -> Slot {
    Slot::new(Value::text(t))
}

fn number_at(reached: Reached<'_>) -> f64 {
    match reached {
        Reached::Slot(slot) => match slot.value() {
            Some(Value::Literal(Literal::Number(n))) => *n,
            other => panic!("not a number: {other:?}"),
        },
        other => panic!("not a slot: {other:?}"),
    }
}

fn text_at(reached: Reached<'_>) -> String {
    match reached {
        Reached::Slot(slot) => match slot.value() {
            Some(Value::Literal(Literal::Text(t))) => t.to_string(),
            other => panic!("not text: {other:?}"),
        },
        other => panic!("not a slot: {other:?}"),
    }
}

/// One document with every slot kind:
/// - `Revenue`: a Grid, B3 = 5;
/// - `Sales by region`: a Grid, A1 = 1;
/// - `Chart1`: properties, a nested `_layout`, a List `series`, and `config`
///   holding an Object with its own `data`;
/// - `Sales`: a 2 × 3 Array, row 1 column 2 = 12, and row 2 column 3 an Object;
/// - `Orders`: a Table with `Name` and `Unit price`, three rows;
/// - `Series`: a List 10, 20, 30, 40, 50;
/// - named items `Rate` (0.2), `Prices` (a List) and `Top` (a reference to
///   `Revenue!B3`).
struct Fixture {
    doc: Document,
    revenue: BlockId,
    chart: BlockId,
    orders: BlockId,
    rate: NameId,
    top: NameId,
}

fn block(doc: &mut Document, name: &str, data: Value) -> BlockId {
    let id = doc.add_block();
    doc.set_block_name(id, name).unwrap();
    doc.set_property(id, DATA, Slot::new(data)).unwrap();
    id
}

fn orders_table() -> Table {
    let mut table = Table::new(&["Name", "Unit price"]).unwrap();
    for (name, price) in [("Pen", 2.0), ("Ink", 7.0), ("Pad", 4.0)] {
        table.push_row(vec![text(name), number(price)]).unwrap();
    }
    table
}

fn fixture() -> Fixture {
    let mut doc = Document::new();

    let mut grid = Grid::new();
    grid.set(2, 1, number(5.0)).unwrap();
    let revenue = block(&mut doc, "Revenue", grid.into());

    let mut grid = Grid::new();
    grid.set(0, 0, number(1.0)).unwrap();
    block(&mut doc, "Sales by region", grid.into());

    let chart = doc.add_block();
    doc.set_block_name(chart, "Chart1").unwrap();
    doc.set_property(chart, "chart_type", text("bar")).unwrap();
    let mut layout = Object::new();
    layout.set("x", number(80.0)).unwrap();
    doc.set_property(chart, LAYOUT, Slot::new(layout.into())).unwrap();
    let series = List::from_slots([number(1.0), number(2.0), number(3.0)]).unwrap();
    doc.set_property(chart, "series", Slot::new(series.into())).unwrap();
    let mut config = Object::new();
    config
        .set(DATA, Slot::new(List::from_slots([number(9.0)]).unwrap().into()))
        .unwrap();
    doc.set_property(chart, "config", Slot::new(config.into())).unwrap();

    let mut array = Array::new(2, 3).unwrap();
    array.set(0, 1, number(12.0)).unwrap();
    let mut note = Object::new();
    note.set("note", text("check")).unwrap();
    array.set(1, 2, Slot::new(note.into())).unwrap();
    block(&mut doc, "Sales", array.into());

    let orders = block(&mut doc, "Orders", orders_table().into());

    let series = List::from_slots([10.0, 20.0, 30.0, 40.0, 50.0].map(number)).unwrap();
    block(&mut doc, "Series", series.into());

    let rate = doc.add_named_item("Rate", number(0.2)).unwrap();
    let prices = List::from_slots([number(3.0), number(4.0)]).unwrap();
    doc.add_named_item("Prices", Slot::new(prices.into())).unwrap();
    let b3 = doc.address("Revenue!B3").unwrap();
    let top = doc.add_named_reference("Top", b3).unwrap();

    Fixture {
        doc,
        revenue,
        chart,
        orders,
        rate,
        top,
    }
}

/// Every display text the fixture can write, one per slot kind (R41).
const ROUND_TRIPS: [&str; 16] = [
    "Revenue!B3",
    "Revenue!A1",
    "Revenue!XFD1048576",
    "'Sales by region'!A1",
    "Chart1.chart_type",
    "Chart1._layout.x",
    "Chart1._name",
    "Chart1.series[2]",
    "Chart1.config.data[1]",
    "Sales[1][2]",
    "Sales[2][3].note",
    "Orders[Name][3]",
    "Orders[Unit price][1]",
    "Series[5]",
    "Prices[2]",
    "Rate",
];

#[test]
fn r40_every_slot_kind_has_a_numeric_address() {
    let mut f = fixture();
    let data = f.doc.keys.intern(DATA);
    let name = Table::field_id;

    let b3 = Address::block(f.revenue).then(Step::Key(data)).then(Step::Cell(2, 1));
    assert_eq!(number_at(f.doc.reach(&b3).unwrap()), 5.0);

    let series = f.doc.keys.intern("series");
    let item = Address::block(f.chart).then(Step::Key(series)).then(Step::Item(1));
    assert_eq!(number_at(f.doc.reach(&item).unwrap()), 2.0);

    let chart_type = f.doc.keys.intern("chart_type");
    let property = Address::block(f.chart).then(Step::Key(chart_type));
    assert_eq!(text_at(f.doc.reach(&property).unwrap()), "bar");

    let field = name(&orders_table(), "Unit price").unwrap();
    let cell = Address::block(f.orders)
        .then(Step::Key(data))
        .then(Step::Field(field, 1));
    assert_eq!(number_at(f.doc.reach(&cell).unwrap()), 7.0);

    let element = f.doc.clone().address("Sales[1][2]").unwrap();
    assert_eq!(element.path[1], Step::Element(0, 1));
    assert_eq!(number_at(f.doc.reach(&element).unwrap()), 12.0);

    assert_eq!(number_at(f.doc.reach(&Address::name(f.rate)).unwrap()), 0.2);

    // Every address holds ids and positions only.
    for step in [&b3, &item, &property, &cell, &element]
        .iter()
        .flat_map(|a| a.path.iter())
    {
        assert!(matches!(
            step,
            Step::Key(_) | Step::Item(_) | Step::Element(..) | Step::Cell(..) | Step::Field(..)
        ));
    }
}

#[test]
fn r40_addresses_survive_renames() {
    let mut f = fixture();
    let b3 = f.doc.address("Revenue!B3").unwrap();
    let price = f.doc.address("Orders['Unit price'][2]").unwrap();
    let rate = f.doc.address("Rate").unwrap();

    f.doc.set_block_name(f.revenue, "Income").unwrap();
    f.doc.rename_named_item(f.rate, "Tax rate").unwrap();

    assert_eq!(number_at(f.doc.reach(&b3).unwrap()), 5.0);
    assert_eq!(number_at(f.doc.reach(&price).unwrap()), 7.0);
    assert_eq!(number_at(f.doc.reach(&rate).unwrap()), 0.2);
    assert_eq!(f.doc.address_text(&b3).unwrap(), "Income!B3");
    assert_eq!(f.doc.address_text(&price).unwrap(), "Orders[Unit price][2]");
    assert_eq!(f.doc.address_text(&rate).unwrap(), "'Tax rate'");
    // The reference held by `Top` uses the id too.
    assert_eq!(number_at(f.doc.reach(&Address::name(f.top)).unwrap()), 5.0);
}

#[test]
fn r40_a_key_removed_and_added_again_keeps_its_address() {
    let mut f = fixture();
    let address = f.doc.address("Chart1.chart_type").unwrap();
    f.doc.remove_property(f.chart, "chart_type").unwrap();
    f.doc.set_property(f.chart, "CHART_TYPE", text("line")).unwrap();
    assert_eq!(f.doc.address("chart1.chart_type").unwrap(), address);
    assert_eq!(text_at(f.doc.reach(&address).unwrap()), "line");
    // The text uses the Object's own spelling (R27).
    assert_eq!(f.doc.address_text(&address).unwrap(), "Chart1.CHART_TYPE");
}

#[test]
fn r40_keys_are_interned_once_per_document_without_case() {
    let mut f = fixture();
    let a = f.doc.address("Chart1.chart_type").unwrap();
    let b = f.doc.address("Chart1.Chart_Type").unwrap();
    assert_eq!(a, b);
    assert_eq!(f.doc.keys().id("CHART_TYPE"), f.doc.keys().id("chart_type"));
}

#[test]
fn r40_a_named_items_slot_starts_from_its_id() {
    let mut f = fixture();
    let rate = f.doc.address("Rate").unwrap();
    assert_eq!(rate, Address::name(f.rate));
    let prices = f.doc.address("Prices[2]").unwrap();
    assert!(matches!(prices.root, Root::Name(_)));
    assert_eq!(prices.path, [Step::Item(1)]);
    assert_eq!(number_at(f.doc.reach(&prices).unwrap()), 4.0);
}

#[test]
fn r41_display_text_round_trips() {
    let mut f = fixture();
    for text in ROUND_TRIPS {
        let address = f.doc.address(text).unwrap_or_else(|e| panic!("{text}: {e:?}"));
        assert_eq!(f.doc.address_text(&address).unwrap(), text);
    }
}

#[test]
fn r41_a_block_name_with_a_space_is_quoted() {
    let mut f = fixture();
    let a1 = f.doc.address("'Sales by region'!A1").unwrap();
    assert_eq!(number_at(f.doc.reach(&a1).unwrap()), 1.0);

    // A named item with a space is quoted the same way.
    f.doc.rename_named_item(f.rate, "Tax rate").unwrap();
    assert_eq!(f.doc.address_text(&Address::name(f.rate)).unwrap(), "'Tax rate'");
    assert_eq!(f.doc.address("'Tax rate'").unwrap(), Address::name(f.rate));
}

#[test]
fn r41_the_long_form_is_read_and_the_short_form_written() {
    let mut f = fixture();
    for (long, short) in [
        ("Sales.data[1][2]", "Sales[1][2]"),
        ("Revenue.data!B3", "Revenue!B3"),
        ("Orders.data[Name][1]", "Orders[Name][1]"),
        ("Series.data[2]", "Series[2]"),
    ] {
        let address = f.doc.address(long).unwrap();
        assert_eq!(address, f.doc.address(short).unwrap(), "{long}");
        assert_eq!(f.doc.address_text(&address).unwrap(), short);
    }
    // `data` on its own, or below the block, is written out.
    let data = f.doc.address("Series.data").unwrap();
    assert_eq!(f.doc.address_text(&data).unwrap(), "Series.data");
}

#[test]
fn r41_an_address_whose_block_is_gone_is_missing() {
    let mut f = fixture();
    let b3 = f.doc.address("Revenue!B3").unwrap();
    f.doc.remove_block(f.revenue).unwrap();
    assert_eq!(f.doc.reach(&b3).map(|_| ()), Err(EngineError::MissingBlock));
    assert_eq!(f.doc.address_text(&b3), Err(EngineError::MissingBlock));
}

#[test]
fn r41_a_block_with_no_name_has_no_display_text() {
    let mut doc = Document::new();
    let id = doc.add_block();
    doc.set_property(id, "title", text("Plan")).unwrap();
    let title = Address::block(id).then(Step::Key(doc.keys.intern("title")));
    assert_eq!(doc.address_text(&title), Err(EngineError::UnnamedBlock));
    assert_eq!(doc.address_text(&Address::block(id)), Err(EngineError::UnnamedBlock));
    // The stored address still reaches it.
    assert_eq!(text_at(doc.reach(&title).unwrap()), "Plan");
}

#[test]
fn r42_grid_addresses_are_by_position() {
    let mut f = fixture();
    let data = f.doc.keys().id(DATA).unwrap();
    let b3 = f.doc.address("Revenue!B3").unwrap();
    assert_eq!(b3.path, [Step::Key(data), Step::Cell(2, 1)]);
    // An empty cell inside the grid is still an address.
    let empty = f.doc.address("Revenue!C9").unwrap();
    assert!(matches!(f.doc.reach(&empty).unwrap(), Reached::Blank));
    assert_eq!(f.doc.address_text(&empty).unwrap(), "Revenue!C9");
}

#[test]
fn r42_column_letters_round_trip() {
    for (column, letters) in [
        (0, "A"),
        (25, "Z"),
        (26, "AA"),
        (51, "AZ"),
        (701, "ZZ"),
        (702, "AAA"),
        (16_383, "XFD"),
    ] {
        assert_eq!(column_letters(column), letters);
        assert_eq!(column_position(letters), Some(column));
    }
    assert_eq!(column_position("AAAA"), Some(18_278));
    assert_eq!(column_position(&"Z".repeat(40)), Some(u32::MAX));
    for letters in ["", "a", "A1"] {
        assert_eq!(column_position(letters), None, "{letters:?}");
    }
}

#[test]
fn r43_table_addresses_use_field_ids_and_current_rows() {
    let mut f = fixture();
    let price = f.doc.address("Orders['Unit price'][3]").unwrap();
    let mut table = orders_table();
    assert_eq!(number_at(f.doc.reach(&price).unwrap()), 4.0);
    assert_eq!(f.doc.address_text(&price).unwrap(), "Orders[Unit price][3]");
    // Rows are by current position: removing the first row moves what [3]
    // points at.
    let row_two = f.doc.address("Orders['Unit price'][2]").unwrap();
    table.take_rows(0, 1).unwrap();
    f.doc.set_property(f.orders, DATA, Slot::new(table.into())).unwrap();
    assert_eq!(number_at(f.doc.reach(&row_two).unwrap()), 4.0);
    assert_eq!(f.doc.reach(&price).map(|_| ()), Err(EngineError::OutOfRange));
}

#[test]
fn r44_arrays_and_lists_count_from_one() {
    let mut f = fixture();
    assert_eq!(f.doc.address("Sales[1][2]").unwrap().path[1], Step::Element(0, 1));
    assert_eq!(f.doc.address("Series[1]").unwrap().path[1], Step::Item(0));
    let fifth = f.doc.address("Series[5]").unwrap();
    assert_eq!(number_at(f.doc.reach(&fifth).unwrap()), 50.0);
    // Only a Grid uses A1.
    assert_eq!(f.doc.address("Sales!A1"), Err(EngineError::InvalidReference));
}

#[test]
fn r45_a_whole_value_covers_everything_inside() {
    let mut f = fixture();
    let chart = f.doc.address("Chart1").unwrap();
    let series = f.doc.address("Chart1.series").unwrap();
    let item = f.doc.address("Chart1.series[2]").unwrap();
    let sibling = f.doc.address("Chart1.chart_type").unwrap();
    let sales = f.doc.address("Sales").unwrap();
    let element = f.doc.address("Sales[2][3].note").unwrap();
    assert!(series.covers(&item) && series.covers(&series));
    assert!(chart.covers(&item) && chart.covers(&sibling));
    assert!(!series.covers(&sibling) && !item.covers(&series));
    assert!(sales.covers(&element) && !chart.covers(&element));
}

#[test]
fn r46_every_property_is_readable_by_path() {
    let mut f = fixture();
    // Internal properties, nested ones, and ones added later: no export list.
    for text in [
        "Chart1._name",
        "Chart1._layout",
        "Chart1._layout.x",
        "Chart1.config.data",
    ] {
        f.doc.address(text).unwrap_or_else(|e| panic!("{text}: {e:?}"));
    }
    f.doc.set_property(f.chart, "_plugin_state", text("on")).unwrap();
    let added = f.doc.address("Chart1._plugin_state").unwrap();
    assert_eq!(text_at(f.doc.reach(&added).unwrap()), "on");
    let name = f.doc.address("Chart1._name").unwrap();
    assert_eq!(text_at(f.doc.reach(&name).unwrap()), "Chart1");
}

#[test]
fn r50_a_named_item_holds_a_value_or_a_reference() {
    let mut f = fixture();
    assert_eq!(number_at(f.doc.reach(&Address::name(f.rate)).unwrap()), 0.2);
    // A reference is followed, and steps go on from its target.
    assert_eq!(number_at(f.doc.reach(&Address::name(f.top)).unwrap()), 5.0);
    let series = f.doc.address("Chart1.series").unwrap();
    let points = f.doc.add_named_reference("Points", series).unwrap();
    let second = Address::name(points).then(Step::Item(1));
    assert_eq!(number_at(f.doc.reach(&second).unwrap()), 2.0);
    assert_eq!(f.doc.address_text(&second).unwrap(), "Points[2]");
}

#[test]
fn r50_a_named_item_can_hold_any_kind_but_a_grid() {
    let mut doc = Document::new();
    let values = [
        Value::Empty,
        Value::text("x"),
        Value::error(ErrorKind::NotAvailable),
        Object::new().into(),
        List::new().into(),
        Array::new(1, 1).unwrap().into(),
        Table::new(&["A"]).unwrap().into(),
    ];
    for (n, value) in values.into_iter().enumerate() {
        doc.add_named_item(&format!("Item{n}"), Slot::new(value)).unwrap();
    }
    let grid = Slot::new(Grid::new().into());
    assert_eq!(doc.add_named_item("Cells", grid), Err(EngineError::GridNotAllowed));
    assert!(!doc.namespace().is_taken("Cells"));
}

#[test]
fn r50_a_named_items_value_is_the_first_level() {
    // A value as deep as the limit allows (R134): 16 levels.
    let mut value = Value::from(List::from_slots([number(1.0)]).unwrap());
    for _ in 1..crate::limits::MAX_DEPTH {
        value = List::from_slots([Slot::new(value)]).unwrap().into();
    }
    assert_eq!(value.depth(), crate::limits::MAX_DEPTH);
    let mut doc = Document::new();
    // No block holds a named item, so its value is level 1 and fits.
    doc.add_named_item("Deep", Slot::new(value.clone())).unwrap();
    // Under a block, which is level 1 itself, the same value is one too deep.
    let id = doc.add_block();
    let result = doc.set_property(id, "deep", Slot::new(value));
    assert_eq!(result.map(|_| ()), Err(EngineError::TooDeep));
}

#[test]
fn r50_named_items_share_the_namespace_and_follow_r13() {
    let mut f = fixture();
    assert_eq!(f.doc.namespace().owner("rate"), Some(Owner::Name(f.rate)));
    assert_eq!(
        f.doc.add_named_item("REVENUE", number(1.0)),
        Err(EngineError::InvalidBlockName)
    );
    assert_eq!(
        f.doc.add_named_item("revenue", number(1.0)),
        Err(EngineError::NameTaken)
    );
    assert_eq!(
        f.doc.add_named_item("A1", number(1.0)),
        Err(EngineError::InvalidBlockName)
    );
    assert_eq!(
        f.doc.add_named_item("x²", number(1.0)),
        Err(EngineError::InvalidBlockName)
    );
    let block = f.doc.add_block();
    assert_eq!(f.doc.set_block_name(block, "RATE"), Err(EngineError::InvalidBlockName));
    assert_eq!(f.doc.set_block_name(block, "rate"), Err(EngineError::NameTaken));
    assert_eq!(f.doc.rename_named_item(f.rate, "Chart1"), Err(EngineError::NameTaken));
    // A refused rename keeps the old name.
    assert_eq!(f.doc.named_item(f.rate).map(|item| &*item.name), Some("Rate"));
}

#[test]
fn r50_renaming_keeps_the_id_and_removing_frees_the_name() {
    let mut f = fixture();
    f.doc.rename_named_item(f.rate, "Growth").unwrap();
    assert!(!f.doc.namespace().is_taken("Rate"));
    assert_eq!(f.doc.namespace().owner("growth"), Some(Owner::Name(f.rate)));
    f.doc.rename_named_item(f.rate, "growth").unwrap();
    let removed = f.doc.remove_named_item(f.rate).unwrap();
    assert_eq!(&*removed.name, "growth");
    assert!(!f.doc.namespace().is_taken("growth"));
    assert_eq!(
        f.doc.reach(&Address::name(f.rate)).map(|_| ()),
        Err(EngineError::MissingBlock)
    );
    assert_eq!(
        f.doc.remove_named_item(f.rate).map(|_| ()),
        Err(EngineError::MissingBlock)
    );
    // Ids are never reused (R11).
    let again = f.doc.add_named_item("Rate", number(1.0)).unwrap();
    assert_ne!(again, f.rate);
}

#[test]
fn r87_name_lookups_ignore_case() {
    let mut f = fixture();
    for (typed, written) in [
        ("revenue!B3", "Revenue!B3"),
        ("chart1.CHART_TYPE", "Chart1.chart_type"),
        ("ORDERS[name][1]", "Orders[Name][1]"),
        ("orders['UNIT PRICE'][1]", "Orders[Unit price][1]"),
        ("'sales BY region'!A1", "'Sales by region'!A1"),
        ("rAtE", "Rate"),
    ] {
        let address = f.doc.address(typed).unwrap_or_else(|e| panic!("{typed}: {e:?}"));
        assert_eq!(f.doc.address_text(&address).unwrap(), written);
    }
}

#[test]
fn r13_a_cell_reference_is_uppercase_only() {
    let mut f = fixture();
    // A block named `a1` is a name.
    let id = f.doc.add_block();
    f.doc.set_block_name(id, "a1").unwrap();
    f.doc.set_property(id, "x", number(1.0)).unwrap();
    let x = f.doc.address("a1.x").unwrap();
    assert_eq!(f.doc.address_text(&x).unwrap(), "a1.x");
}

#[test]
fn r41_an_absent_property_is_missing_property() {
    let mut f = fixture();
    let missing = EngineError::MissingProperty;
    let address = f.doc.address("Chart1.chart_type").unwrap();
    f.doc.remove_property(f.chart, "chart_type").unwrap();
    assert_eq!(f.doc.reach(&address).map(|_| ()), Err(missing));
    assert_eq!(f.doc.address_text(&address), Err(missing));
}

#[test]
fn r41_a_quote_inside_quotes_is_doubled() {
    let mut doc = Document::new();
    let id = doc.add_block();
    doc.set_block_name(id, "People").unwrap();
    let mut table = Table::new(&["Owner's name", "Bob''s"]).unwrap();
    table.push_row(vec![text("Ada"), text("x")]).unwrap();
    let field = table.field_id("owner's name").unwrap();
    doc.set_property(id, DATA, Slot::new(table.into())).unwrap();
    let data = doc.keys.intern(DATA);
    let cell = Address::block(id).then(Step::Key(data)).then(Step::Field(field, 0));
    assert_eq!(text_at(doc.reach(&cell).unwrap()), "Ada");
    assert_eq!(doc.address_text(&cell).unwrap(), "People[Owner's name][1]");
    assert_eq!(doc.address("People['Owner''s name'][1]").unwrap(), cell);
    let doubled = doc.address("People['Bob''''s'][1]").unwrap();
    assert_eq!(doc.address_text(&doubled).unwrap(), "People[Bob''s][1]");
}

#[test]
fn r41_data_before_a_key_is_written_out() {
    let mut doc = Document::new();
    let id = doc.add_block();
    doc.set_block_name(id, "Box").unwrap();
    let mut inner = Object::new();
    inner.set("x", number(1.0)).unwrap();
    doc.set_property(id, DATA, Slot::new(inner.into())).unwrap();
    doc.set_property(id, "x", number(2.0)).unwrap();
    let inside = doc.address("Box.data.x").unwrap();
    let written = doc.address_text(&inside).unwrap();
    assert_eq!(written, "Box.data.x");
    assert_eq!(doc.address(&written).unwrap(), inside);
    assert_eq!(number_at(doc.reach(&inside).unwrap()), 1.0);
    let outside = doc.address("Box.x").unwrap();
    assert_ne!(inside, outside);
    assert_eq!(number_at(doc.reach(&outside).unwrap()), 2.0);
}

#[test]
fn r41_a_quoted_plain_name_is_read_and_written_without_quotes() {
    let mut f = fixture();
    let quoted = f.doc.address("'Revenue'!A1").unwrap();
    assert_eq!(quoted, f.doc.address("Revenue!A1").unwrap());
    assert_eq!(f.doc.address_text(&quoted).unwrap(), "Revenue!A1");
    let field = f.doc.address("Orders['Name'][1]").unwrap();
    assert_eq!(f.doc.address_text(&field).unwrap(), "Orders[Name][1]");
}

#[test]
fn r41_a_cell_past_the_limits_is_out_of_range_however_long() {
    let mut f = fixture();
    for text in ["Revenue!ZZZ1", "Revenue!ZZZZ1", "Revenue!AAAAAAAAAAAAAAAAAAAAAA1"] {
        assert_eq!(f.doc.address(text), Err(EngineError::OutOfRange), "{text}");
    }
}

#[test]
fn r50_a_reference_to_a_missing_slot_is_stored_as_it_is() {
    let mut f = fixture();
    let id = f.doc.add_named_reference("Gone", Address::block(BlockId(999))).unwrap();
    assert_eq!(
        f.doc.reach(&Address::name(id)).map(|_| ()),
        Err(EngineError::MissingBlock)
    );
    // A reference whose block is removed later is kept.
    f.doc.remove_block(f.revenue).unwrap();
    assert_eq!(
        f.doc.reach(&Address::name(f.top)).map(|_| ()),
        Err(EngineError::MissingBlock)
    );
    assert!(f.doc.named_item(f.top).is_some());
}

#[test]
fn r50_named_references_in_a_loop_answer_cycle() {
    let mut doc = Document::new();
    // Alpha points at item 1 before it exists; item 1 then points at Alpha.
    let a = doc.add_named_reference("Alpha", Address::name(NameId(1))).unwrap();
    let b = doc.add_named_reference("Beta", Address::name(a)).unwrap();
    assert_eq!(b, NameId(1));
    let looped = Err(EngineError::Cycle);
    assert_eq!(doc.reach(&Address::name(a)).map(|_| ()), looped);
    assert_eq!(doc.reach(&Address::name(b)).map(|_| ()), looped);
}

#[test]
fn r87_names_compare_by_case_folding_with_no_locale() {
    let mut doc = Document::new();
    let greek = doc.add_block();
    doc.set_block_name(greek, "Οδος").unwrap();
    doc.set_property(greek, "ΟΔΟΣ", number(1.0)).unwrap();
    // Final sigma folds like any sigma.
    assert!(doc.namespace().is_taken("οδοσ"));
    assert!(doc.namespace().is_taken("ΟΔΟΣ"));
    assert!(doc.block(greek).unwrap().get("οδος").is_some());
    assert!(doc.block(greek).unwrap().get("οδοσ").is_some());
    let mut table = Table::new(&["Straße"]).unwrap();
    assert_eq!(table.add_field("STRASSE"), Err(EngineError::NameTaken));
    // No locale: I matches i, while İ and ı match neither.
    let turkish = doc.add_block();
    doc.set_block_name(turkish, "Iris").unwrap();
    assert!(doc.namespace().is_taken("iris"));
    assert!(!doc.namespace().is_taken("ıris"));
    assert!(!doc.namespace().is_taken("İris"));
    doc.add_sheet("İzmir").unwrap();
    doc.add_sheet("ızmir").unwrap();
    doc.add_sheet("izmir").unwrap();
    assert_eq!(doc.add_sheet("Izmir"), Err(EngineError::NameTaken));
}

#[test]
fn r11_name_holds_only_a_text_literal() {
    let mut doc = Document::new();
    let id = doc.add_block();
    for value in [
        Value::number(1.0),
        Value::boolean(true),
        Value::Empty,
        List::from_slots([text("Revenue")]).unwrap().into(),
    ] {
        let result = doc.set_property(id, NAME, Slot::new(value));
        assert_eq!(result.map(|_| ()), Err(EngineError::InvalidBlockName));
    }
    // A formula is refused too, even one that gives text.
    let formula = doc
        .compile("=\"Revenue\"", &Address::block(id), &Functions::new())
        .unwrap();
    assert_eq!(
        doc.set_property(id, NAME, Slot::from(formula)).map(|_| ()),
        Err(EngineError::InvalidBlockName)
    );
    assert_eq!(doc.block_name(id), None);
}

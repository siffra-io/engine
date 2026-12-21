//! R60, R61, R63, R65: the style dictionary, number format codes, the style
//! cascade, and the validation table.

use super::PushRow;
use crate::document::DATA;
use crate::*;

fn number(n: f64) -> Slot {
    Slot::new(Value::number(n))
}

/// An Object with these properties, in this order.
fn object(properties: &[(&str, Value)]) -> Object {
    let mut object = Object::new();
    for (key, value) in properties {
        object.set(key, Slot::new(value.clone())).unwrap();
    }
    object
}

fn bold() -> Object {
    object(&[("family", Value::text("Geist")), ("bold", Value::boolean(true))])
}

fn fill(color: &str) -> Object {
    object(&[("color", Value::text(color))])
}

fn look(font: Option<Object>, fill: Option<Object>, format: Option<&str>) -> LookParts {
    LookParts {
        font,
        fill,
        number_format: format.map(String::from),
        ..LookParts::default()
    }
}

fn invalid_format<T: std::fmt::Debug>(result: Result<T, EngineError>) -> bool {
    matches!(result, Err(EngineError::InvalidFormat))
}

// --- R60: the style dictionary ---------------------------------------------

#[test]
fn r60_a_look_is_stored_once() {
    let mut doc = Document::new();
    let first = doc
        .add_style(look(Some(bold()), Some(fill("cobalt")), Some("0.00")))
        .unwrap();
    let again = doc
        .add_style(look(Some(bold()), Some(fill("cobalt")), Some("0.00")))
        .unwrap();
    assert_eq!(first, again);
    assert_eq!(doc.styles().len(), 1);
}

#[test]
fn r60_each_part_is_stored_once_across_looks() {
    let mut doc = Document::new();
    let a = doc
        .add_style(look(Some(bold()), Some(fill("cobalt")), Some("0.00")))
        .unwrap();
    let b = doc
        .add_style(look(Some(bold()), Some(fill("paper")), Some("0.00")))
        .unwrap();
    assert_ne!(a, b);
    let styles = doc.styles();
    let (a, b) = (styles.look(a).unwrap(), styles.look(b).unwrap());
    assert_eq!(a.font, b.font);
    assert_eq!(a.number_format, b.number_format);
    assert_ne!(a.fill, b.fill);
    assert_eq!(styles.part_count(PartKind::Font), 1);
    assert_eq!(styles.part_count(PartKind::Fill), 2);
    assert_eq!(styles.format_count(), 1);
    assert_eq!(styles.format(a.number_format.unwrap()), Some("0.00"));
}

#[test]
fn r60_a_look_is_the_set_of_its_part_ids() {
    let mut doc = Document::new();
    let parts = LookParts {
        font: Some(bold()),
        fill: Some(fill("cobalt")),
        border: Some(object(&[("left", Value::text("thin"))])),
        alignment: Some(object(&[("horizontal", Value::text("right"))])),
        protection: Some(object(&[("locked", Value::boolean(false))])),
        number_format: Some("#,##0".into()),
        based_on: None,
    };
    let id = doc.add_style(parts).unwrap();
    let styles = doc.styles();
    let look = styles.look(id).unwrap();
    for (kind, part) in [
        (PartKind::Font, look.font),
        (PartKind::Fill, look.fill),
        (PartKind::Border, look.border),
        (PartKind::Alignment, look.alignment),
        (PartKind::Protection, look.protection),
    ] {
        let part = part.unwrap_or_else(|| panic!("{kind:?} missing"));
        assert!(styles.part(kind, part).is_some(), "{kind:?}");
    }
}

#[test]
fn r60_an_empty_look_answers_invalid_shape() {
    // No style is no id, so a look with no parts never gets one.
    let mut doc = Document::new();
    assert_eq!(doc.add_style(LookParts::default()), Err(EngineError::InvalidShape));
    assert!(doc.styles().is_empty());
    assert_eq!(doc.add_style(look(Some(bold()), None, None)), Ok(StyleId(1)));
}

#[test]
fn r60_parts_compare_keys_without_case_and_ignore_order() {
    let mut doc = Document::new();
    let first = doc.add_style(look(Some(bold()), None, None)).unwrap();
    let respelled = object(&[("BOLD", Value::boolean(true)), ("Family", Value::text("Geist"))]);
    let second = doc.add_style(look(Some(respelled), None, None)).unwrap();
    assert_eq!(first, second);
    // The first spelling and order are kept.
    let font = doc.styles().look(first).unwrap().font.unwrap();
    let stored = doc.styles().part(PartKind::Font, font).unwrap();
    assert_eq!(stored.keys().collect::<Vec<_>>(), ["family", "bold"]);
    // Inside nested Objects too.
    let nested = |a: Object| object(&[("left", a.into())]);
    let one = nested(object(&[("style", Value::text("thin")), ("color", Value::text("ink"))]));
    let two = nested(object(&[("COLOR", Value::text("ink")), ("Style", Value::text("thin"))]));
    let one = doc
        .add_style(LookParts {
            border: Some(one),
            ..LookParts::default()
        })
        .unwrap();
    let two = doc
        .add_style(LookParts {
            border: Some(two),
            ..LookParts::default()
        })
        .unwrap();
    assert_eq!(one, two);
}

#[test]
fn r60_part_values_compare_exactly() {
    let mut doc = Document::new();
    let geist = doc.add_style(look(Some(bold()), None, None)).unwrap();
    let lower = object(&[("family", Value::text("geist")), ("bold", Value::boolean(true))]);
    let other = doc.add_style(look(Some(lower), None, None)).unwrap();
    assert_ne!(geist, other);
    let one = object(&[("size", Value::number(1.0))]);
    let text_one = object(&[("size", Value::text("1"))]);
    let a = doc.add_style(look(Some(one), None, None)).unwrap();
    let b = doc.add_style(look(Some(text_one), None, None)).unwrap();
    assert_ne!(a, b);
    // A list's order is its content.
    let list = |items: [f64; 2]| {
        let list = List::from_slots(items.map(number)).unwrap();
        object(&[("dash", list.into())])
    };
    let c = doc
        .add_style(LookParts {
            border: Some(list([1.0, 2.0])),
            ..LookParts::default()
        })
        .unwrap();
    let d = doc
        .add_style(LookParts {
            border: Some(list([2.0, 1.0])),
            ..LookParts::default()
        })
        .unwrap();
    assert_ne!(c, d);
    assert_eq!(doc.styles().part_count(PartKind::Font), 4);
}

#[test]
fn r60_parts_are_objects_the_engine_doesnt_interpret() {
    let mut doc = Document::new();
    let odd = object(&[
        ("anything", Value::text("goes")),
        ("weight", Value::number(-3.5)),
        ("nested", object(&[("deep", Value::boolean(false))]).into()),
        ("missing", Value::Empty),
    ]);
    let id = doc
        .add_style(LookParts {
            font: Some(odd),
            ..LookParts::default()
        })
        .unwrap();
    let font = doc.styles().look(id).unwrap().font.unwrap();
    assert_eq!(doc.styles().part(PartKind::Font, font).unwrap().len(), 4);
}

#[test]
fn r60_style_ids_start_at_1_and_are_never_reused() {
    let mut doc = Document::new();
    let first = doc.add_style(look(Some(bold()), None, None)).unwrap();
    assert_eq!(first, StyleId(1));
    let second = doc.add_style(look(None, Some(fill("cobalt")), None)).unwrap();
    assert_eq!(second, StyleId(2));
    assert!(doc.styles().look(StyleId(0)).is_none());
    // Unused looks are kept (open question 27): nothing removes them.
    assert_eq!(doc.styles().len(), 2);
}

#[test]
fn r60_a_dangling_style_id_answers_missing_style() {
    let mut doc = Document::new();
    let style = doc.add_style(look(Some(bold()), None, None)).unwrap();
    let block = doc.add_block();
    let styled = |id: u32| Slot::new(Value::number(1.0)).with_style(StyleId(id));
    // A slot of the block.
    doc.set_property(block, "total", styled(style.0)).unwrap();
    for id in [0, 2, 99] {
        assert_eq!(
            doc.set_property(block, "total", styled(id)).map(|_| ()),
            Err(EngineError::MissingStyle),
            "{id}"
        );
    }
    // Deep inside a value.
    let list = List::from_slots([number(1.0), styled(7)]).unwrap();
    let nested = object(&[("items", list.into())]);
    assert_eq!(
        doc.set_property(block, "nested", Slot::new(nested.into())).map(|_| ()),
        Err(EngineError::MissingStyle)
    );
    // A Grid cell, row or column.
    let mut cell = Grid::new();
    cell.set(3, 3, styled(5)).unwrap();
    let mut row = Grid::new();
    row.set_row_style(3, Some(StyleId(5))).unwrap();
    let mut column = Grid::new();
    column.set_column_style(3, Some(StyleId(5))).unwrap();
    for grid in [cell, row, column] {
        assert_eq!(
            doc.set_property(block, DATA, Slot::new(grid.into())).map(|_| ()),
            Err(EngineError::MissingStyle)
        );
    }
    // An Array's column, a Table's row and field.
    let mut array = Array::new(2, 2).unwrap();
    array.set_column_style(1, Some(StyleId(5))).unwrap();
    let mut row_styled = Table::new(&["Name"]).unwrap();
    row_styled.push_row(vec![number(1.0)]).unwrap();
    row_styled.set_row_style(0, Some(StyleId(5))).unwrap();
    let mut field_styled = Table::new(&["Name"]).unwrap();
    let field = field_styled.field_id("Name").unwrap();
    field_styled.set_field_style(field, Some(StyleId(5))).unwrap();
    for value in [Value::from(array), row_styled.into(), field_styled.into()] {
        assert_eq!(
            doc.set_property(block, "values", Slot::new(value)).map(|_| ()),
            Err(EngineError::MissingStyle)
        );
    }
    // A named item, and a refused change changes nothing.
    assert_eq!(
        doc.add_named_item("Rate", styled(9)).map(|_| ()),
        Err(EngineError::MissingStyle)
    );
    assert!(doc.namespace().owner("Rate").is_none());
    assert!(doc.block(block).unwrap().get("values").is_none());
    // A part's own properties are slots too.
    let font = object(&[("family", Value::text("Geist"))]);
    let mut font = font;
    font.set("size", styled(9)).unwrap();
    assert_eq!(
        doc.add_style(LookParts {
            font: Some(font),
            ..LookParts::default()
        }),
        Err(EngineError::MissingStyle)
    );
}

// --- R61: number formats ---------------------------------------------------

#[test]
fn r61_a_format_has_up_to_four_sections() {
    assert_eq!(format_sections("0.00").unwrap(), ["0.00"]);
    assert_eq!(format_sections("0;-0").unwrap(), ["0", "-0"]);
    assert_eq!(
        format_sections("0;(0);\"zero\";@").unwrap(),
        ["0", "(0)", "\"zero\"", "@"]
    );
    // Empty sections are a shape like any other.
    assert_eq!(format_sections("0;;").unwrap(), ["0", "", ""]);
    assert_eq!(format_sections("").unwrap(), [""]);
}

#[test]
fn r61_semicolons_in_quotes_brackets_and_escapes_dont_split() {
    assert_eq!(format_sections("\"a;b\"0;0").unwrap(), ["\"a;b\"0", "0"]);
    assert_eq!(format_sections("[Red;Blue]0;0").unwrap(), ["[Red;Blue]0", "0"]);
    assert_eq!(format_sections(r"0\;0;0").unwrap(), [r"0\;0", "0"]);
    // Brackets and backslashes inside quotes are text.
    assert_eq!(format_sections("\"[\\\";0").unwrap(), ["\"[\\\"", "0"]);
    // A quote inside brackets is text.
    assert_eq!(format_sections("[$\"€]0").unwrap(), ["[$\"€]0"]);
    // Escaped quotes and brackets don't open anything.
    assert_eq!(format_sections("\\\"0\\[;0").unwrap(), ["\\\"0\\[", "0"]);
}

#[test]
fn r61_underscore_and_star_take_the_next_character() {
    // `_` and `*` take the next character, as `\` does, so `_;` and `*;` don't
    // split a section.
    assert_eq!(format_sections("0_;0;0").unwrap(), ["0_;0", "0"]);
    assert_eq!(format_sections("*;0;0").unwrap(), ["*;0", "0"]);
    assert_eq!(format_sections("_)0;_(0").unwrap(), ["_)0", "_(0"]);
    assert!(invalid_format(format_sections("0_")));
    assert!(invalid_format(format_sections("0*")));
}

#[test]
fn r61_a_bad_shape_answers_invalid_format() {
    for code in ["0;0;0;0;0", "\"open", "[Red", "Red]", "[[Red]]", "0\\", "0;\"a"] {
        assert!(invalid_format(format_sections(code)), "{code:?}");
    }
    let mut doc = Document::new();
    assert!(invalid_format(doc.add_style(look(
        Some(bold()),
        None,
        Some("0;0;0;0;0")
    ))));
    // A refused look adds no part.
    assert!(doc.styles().is_empty());
    assert_eq!(doc.styles().part_count(PartKind::Font), 0);
}

#[test]
fn r61_a_format_is_kept_once_by_its_exact_text() {
    let mut doc = Document::new();
    let a = doc.add_style(look(None, None, Some("General"))).unwrap();
    let b = doc.add_style(look(None, None, Some("General"))).unwrap();
    let c = doc.add_style(look(None, None, Some("general"))).unwrap();
    assert_eq!(a, b);
    assert_ne!(a, c);
    assert_eq!(doc.styles().format_count(), 2);
}

// --- R63: the cascade ------------------------------------------------------

/// A document with `count` looks, and one block `Plan`.
fn styled_doc(count: usize) -> (Document, BlockId, Vec<StyleId>) {
    let mut doc = Document::new();
    let ids = (0..count)
        .map(|n| {
            doc.add_style(look(None, Some(fill(&format!("color {n}"))), None))
                .unwrap()
        })
        .collect();
    let block = doc.add_block();
    doc.set_block_name(block, "Plan").unwrap();
    (doc, block, ids)
}

fn data(doc: &mut Document, block: BlockId) -> Address {
    let data = doc.keys.intern(DATA);
    Address::block(block).then(Step::Key(data))
}

#[test]
fn r63_a_grid_cell_shows_its_own_then_its_rows_then_its_columns_style() {
    let (mut doc, block, s) = styled_doc(3);
    let mut grid = Grid::new();
    grid.set(1, 1, number(1.0).with_style(s[0])).unwrap();
    grid.set(1, 2, number(2.0)).unwrap();
    grid.set_row_style(1, Some(s[1])).unwrap();
    grid.set_column_style(1, Some(s[2])).unwrap();
    grid.set_column_style(2, Some(s[2])).unwrap();
    doc.set_property(block, DATA, Slot::new(grid.into())).unwrap();
    let at = data(&mut doc, block);
    let shown = |doc: &Document, row, column| doc.shown_style(&at.clone().then(Step::Cell(row, column)));
    assert_eq!(shown(&doc, 1, 1), Ok(Some(s[0])));
    assert_eq!(shown(&doc, 1, 2), Ok(Some(s[1])));
    // A blank cell cascades too.
    assert_eq!(shown(&doc, 1, 7), Ok(Some(s[1])));
    assert_eq!(shown(&doc, 5, 2), Ok(Some(s[2])));
    assert_eq!(shown(&doc, 5, 7), Ok(None));
}

#[test]
fn r63_an_array_element_cascades_row_then_column() {
    let (mut doc, block, s) = styled_doc(3);
    let mut array = Array::new(3, 3).unwrap();
    array.set(0, 0, number(1.0).with_style(s[0])).unwrap();
    array.set_row_style(0, Some(s[1])).unwrap();
    array.set_column_style(2, Some(s[2])).unwrap();
    doc.set_property(block, "plan", Slot::new(array.into())).unwrap();
    let key = doc.keys.intern("plan");
    let at = |row, column| {
        Address::block(block)
            .then(Step::Key(key))
            .then(Step::Element(row, column))
    };
    assert_eq!(doc.shown_style(&at(0, 0)), Ok(Some(s[0])));
    assert_eq!(doc.shown_style(&at(0, 2)), Ok(Some(s[1])));
    assert_eq!(doc.shown_style(&at(1, 2)), Ok(Some(s[2])));
    assert_eq!(doc.shown_style(&at(1, 1)), Ok(None));
}

#[test]
fn r63_a_table_cell_cascades_row_then_field() {
    let (mut doc, block, s) = styled_doc(3);
    let mut table = Table::new(&["Name", "Price"]).unwrap();
    let (name, price) = (table.field_id("Name").unwrap(), table.field_id("Price").unwrap());
    table.push_row(vec![number(1.0).with_style(s[0]), number(2.0)]).unwrap();
    table.push_row(vec![number(3.0), number(4.0)]).unwrap();
    table.set_row_style(0, Some(s[1])).unwrap();
    table.set_field_style(price, Some(s[2])).unwrap();
    doc.set_property(block, DATA, Slot::new(table.into())).unwrap();
    let base = data(&mut doc, block);
    let at = |field, row| base.clone().then(Step::Field(field, row));
    assert_eq!(doc.shown_style(&at(name, 0)), Ok(Some(s[0])));
    assert_eq!(doc.shown_style(&at(price, 0)), Ok(Some(s[1])));
    assert_eq!(doc.shown_style(&at(price, 1)), Ok(Some(s[2])));
    assert_eq!(doc.shown_style(&at(name, 1)), Ok(None));
}

#[test]
fn r63_other_slots_have_only_their_own_style() {
    let (mut doc, block, s) = styled_doc(1);
    let list = List::from_slots([number(1.0).with_style(s[0]), number(2.0)]).unwrap();
    doc.set_property(block, "series", Slot::new(list.into()).with_style(s[0]))
        .unwrap();
    doc.set_property(block, "plain", number(3.0)).unwrap();
    let series = doc.keys.intern("series");
    let plain = doc.keys.intern("plain");
    let at = Address::block(block).then(Step::Key(series));
    assert_eq!(doc.shown_style(&at), Ok(Some(s[0])));
    assert_eq!(doc.shown_style(&at.clone().then(Step::Item(0))), Ok(Some(s[0])));
    // A list item doesn't take the list's style.
    assert_eq!(doc.shown_style(&at.then(Step::Item(1))), Ok(None));
    assert_eq!(doc.shown_style(&Address::block(block).then(Step::Key(plain))), Ok(None));
    let rate = doc.add_named_item("Rate", number(0.2).with_style(s[0])).unwrap();
    assert_eq!(doc.shown_style(&Address::name(rate)), Ok(Some(s[0])));
}

#[test]
fn r63_a_whole_block_answers_invalid_reference() {
    let (doc, block, _) = styled_doc(0);
    assert_eq!(
        doc.shown_style(&Address::block(block)),
        Err(EngineError::InvalidReference)
    );
}

#[test]
fn r63_a_cell_through_a_named_reference_cascades() {
    let (mut doc, block, s) = styled_doc(1);
    let mut grid = Grid::new();
    grid.set_row_style(4, Some(s[0])).unwrap();
    doc.set_property(block, DATA, Slot::new(grid.into())).unwrap();
    let whole = data(&mut doc, block);
    let sheet = doc.add_named_reference("Sheet", whole).unwrap();
    assert_eq!(
        doc.shown_style(&Address::name(sheet).then(Step::Cell(4, 0))),
        Ok(Some(s[0]))
    );
    let cell = data(&mut doc, block).then(Step::Cell(4, 9));
    let one = doc.add_named_reference("Corner", cell).unwrap();
    assert_eq!(doc.shown_style(&Address::name(one)), Ok(Some(s[0])));
}

#[test]
fn r63_an_address_that_reaches_nothing_answers_its_error() {
    let (mut doc, block, _) = styled_doc(0);
    doc.set_property(block, DATA, Slot::new(Grid::new().into())).unwrap();
    let at = data(&mut doc, block);
    assert_eq!(
        doc.shown_style(&Address::block(BlockId(99)).then(Step::Cell(0, 0))),
        Err(EngineError::MissingBlock)
    );
    assert_eq!(
        doc.shown_style(&at.clone().then(Step::Cell(1_048_576, 0))),
        Err(EngineError::OutOfRange)
    );
    assert_eq!(
        doc.shown_style(&at.then(Step::Item(0))),
        Err(EngineError::InvalidReference)
    );
}

// --- R65: validations ------------------------------------------------------

fn rule(kind: &str) -> Object {
    object(&[("kind", Value::text(kind)), ("min", Value::number(0.0))])
}

#[test]
fn r152_validations_are_one_table_and_equal_ones_are_not_merged() {
    // R152 replaces R65's "kept once by content" for validations: each add
    // is its own rule, so changing one never changes another.
    let mut doc = Document::new();
    let first = doc.add_validation(rule("number")).unwrap();
    let respelled = object(&[("MIN", Value::number(0.0)), ("Kind", Value::text("number"))]);
    let second = doc.add_validation(respelled).unwrap();
    assert_ne!(second, first);
    let other = doc.add_validation(rule("date")).unwrap();
    assert_ne!(first, other);
    assert_eq!(doc.validations().len(), 3);
    assert_eq!(
        doc.validations().get(first).unwrap().keys().collect::<Vec<_>>(),
        ["kind", "min"]
    );
    assert_eq!(
        doc.validations().get(second).unwrap().keys().collect::<Vec<_>>(),
        ["MIN", "Kind"]
    );
}

#[test]
fn r65_validation_ids_start_at_1() {
    let mut doc = Document::new();
    assert_eq!(doc.add_validation(rule("number")).unwrap(), ValidationId(1));
    assert!(doc.validations().get(ValidationId(0)).is_none());
}

#[test]
fn r65_validation_objects_are_not_checked() {
    let mut doc = Document::new();
    doc.add_validation(Object::new()).unwrap();
    doc.add_validation(object(&[("whatever", Value::boolean(true))]))
        .unwrap();
    assert_eq!(doc.validations().len(), 2);
}

#[test]
fn r65_a_slot_points_at_a_validation_by_id() {
    let mut doc = Document::new();
    let id = doc.add_validation(rule("number")).unwrap();
    let block = doc.add_block();
    doc.set_property(block, "total", number(1.0).with_validation(id))
        .unwrap();
    let slot = doc.block(block).unwrap().get("total").unwrap();
    assert_eq!(slot.validation, Some(id));
}

#[test]
fn r65_a_dangling_validation_id_answers_missing_validation() {
    let mut doc = Document::new();
    let block = doc.add_block();
    for id in [0, 1, 5] {
        let slot = number(1.0).with_validation(ValidationId(id));
        assert_eq!(
            doc.set_property(block, "total", slot).map(|_| ()),
            Err(EngineError::MissingValidation)
        );
    }
    let mut grid = Grid::new();
    grid.set(0, 0, Slot::empty().with_validation(ValidationId(3))).unwrap();
    assert_eq!(
        doc.set_property(block, DATA, Slot::new(grid.into())).map(|_| ()),
        Err(EngineError::MissingValidation)
    );
}

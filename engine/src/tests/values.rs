//! R20–R25: values.

use super::PushRow;
use crate::document::DATA;
use crate::limits::MAX_DEPTH;
use crate::shared::Shared;
use crate::*;

fn refused<T: std::fmt::Debug>(result: Result<T, EngineError>, error: EngineError) -> bool {
    matches!(result, Err(e) if e == error)
}

const OUT_OF_RANGE: EngineError = EngineError::OutOfRange;
const NO_GRID: EngineError = EngineError::GridNotAllowed;
const TOO_DEEP: EngineError = EngineError::TooDeep;
const SHAPE: EngineError = EngineError::InvalidShape;
const BAD_NAME: EngineError = EngineError::InvalidName;

fn number(n: f64) -> Slot {
    Slot::new(Value::number(n))
}

/// A value `levels` deep: lists inside lists around a number.
fn nested_lists(levels: usize) -> Value {
    let mut value = Value::from(List::from_slots([number(1.0)]).unwrap());
    for _ in 1..levels {
        value = List::from_slots([Slot::new(value)]).unwrap().into();
    }
    value
}

#[test]
fn r20_every_value_kind_can_be_built() {
    let mut object = Object::new();
    object.set("a", number(1.0)).unwrap();
    let values = [
        Value::Empty,
        Value::text("x"),
        Value::error(ErrorKind::Div0),
        object.into(),
        List::from_slots([number(1.0)]).unwrap().into(),
        Array::new(2, 2).unwrap().into(),
        Table::new(&["Name"]).unwrap().into(),
        Grid::new().into(),
    ];
    let kinds: Vec<ValueKind> = values.iter().map(Value::kind).collect();
    assert_eq!(kinds, ValueKind::ALL);
    // R181: a function value lives only while its formula is worked out, so
    // it's no stored kind.
    let function = Value::Function(Shared::new(crate::eval_local::Function {
        callable: crate::eval_local::Callable::Builtin(crate::functions::FunctionId(0)),
    }));
    assert_eq!(function.kind(), ValueKind::Function);
    assert!(!ValueKind::ALL.contains(&ValueKind::Function));
}

#[test]
fn r20_every_literal_kind_can_be_built() {
    let literals = [
        Literal::Text(Shared::from("x")),
        Literal::Number(1.5),
        Literal::Boolean(true),
        Literal::Date(1.0),
        Literal::Time(0.5),
        Literal::DateTime(1.5),
        Literal::Duration(2.0),
    ];
    let kinds: Vec<LiteralKind> = literals.iter().map(Literal::kind).collect();
    assert_eq!(kinds, LiteralKind::ALL);
}

#[test]
fn r20_empty_is_not_zero_and_not_empty_text() {
    assert_eq!(Value::Empty.kind(), ValueKind::Empty);
    assert_ne!(Value::number(0.0).kind(), ValueKind::Empty);
    assert_ne!(Value::text("").kind(), ValueKind::Empty);
}

#[test]
fn r20_error_has_a_kind_and_room_for_origin_and_cycle() {
    let Value::Error(error) = Value::error(ErrorKind::Cycle) else {
        panic!()
    };
    assert_eq!(error.kind, ErrorKind::Cycle);
    // Addresses come in step 2.
    assert!(error.origin.is_none() && error.addresses.is_empty());
}

#[test]
fn r20_object_keys_use_letters_digits_and_underscores() {
    let mut object = Object::new();
    for key in ["_x", "ünï", "Data", "a1", "chart_type", "매출", "_2"] {
        object.set(key, number(1.0)).unwrap();
    }
    assert_eq!(object.len(), 7);
    for key in ["", "with space", "a.b", "a[1]", "1a", "x-y", "²", "a'b", "٣"] {
        assert!(refused(object.set(key, number(1.0)), BAD_NAME), "{key:?}");
    }
    assert_eq!(object.len(), 7);
}

#[test]
fn r20_array_is_a_rectangle_with_gaps() {
    let mut array = Array::new(2, 3).unwrap();
    array.set(1, 2, number(5.0)).unwrap();
    assert!(array.get(0, 0).unwrap().value().unwrap().is_empty());
    assert_eq!((array.rows(), array.columns()), (2, 3));
    assert!(refused(
        Array::from_rows(vec![vec![number(1.0)], vec![number(1.0), number(2.0)]]),
        SHAPE
    ));
    assert!(refused(array.set(2, 0, number(1.0)), OUT_OF_RANGE));
}

#[test]
fn r20_array_size_stays_inside_the_limits() {
    assert!(refused(Array::new(usize::MAX, 2), OUT_OF_RANGE));
    assert!(refused(Array::new(1_048_577, 1), OUT_OF_RANGE));
    assert!(refused(Array::new(1, 16_385), OUT_OF_RANGE));
    assert!(Array::new(0, 16_384).is_ok());
}

#[test]
fn r90_array_has_at_most_a_million_elements() {
    assert!(Array::new(1_048_576, 1).is_ok());
    assert!(Array::new(64, 16_384).is_ok());
    assert!(refused(Array::new(65, 16_384), OUT_OF_RANGE));
    assert!(refused(Array::new(1_024, 1_025), OUT_OF_RANGE));
}

#[test]
fn r20_a_large_empty_array_stores_nothing() {
    let mut array = Array::new(1_048_576, 1).unwrap();
    assert_eq!(array.filled(), 0);
    assert!(array.get(1_048_575, 0).unwrap().value().unwrap().is_empty());
    array.set(500_000, 0, number(1.0)).unwrap();
    assert_eq!(array.filled(), 1);
    // Writing a gap back removes the element.
    let old = array.set(500_000, 0, Slot::empty()).unwrap();
    assert!(matches!(old.value(), Some(Value::Literal(Literal::Number(n))) if *n == 1.0));
    assert_eq!(array.filled(), 0);
}

#[test]
fn r20_list_has_no_gaps() {
    let mut list = List::from_slots([number(1.0), number(2.0), number(3.0)]).unwrap();
    list.remove(1).unwrap();
    assert_eq!(list.len(), 2);
    assert!(list.iter().all(|slot| !slot.value().unwrap().is_empty()));
    assert!(refused(list.set(9, number(1.0)), OUT_OF_RANGE));
}

#[test]
fn r20_table_rows_under_fields_with_stable_ids() {
    let mut table = Table::new(&["Name", "Amount"]).unwrap();
    let amount = table.field_id("amount").unwrap();
    table.push_row(vec![Slot::new(Value::text("A")), number(10.0)]).unwrap();
    let added = table.add_field("Note").unwrap();
    assert!(table.get(0, added).unwrap().value().unwrap().is_empty());
    assert!(matches!(table.get(0, amount).unwrap().value(), Some(Value::Literal(Literal::Number(n))) if *n == 10.0));
    assert!(refused(table.push_row(vec![number(1.0)]), SHAPE));
    assert!(refused(table.set(5, amount, number(1.0)), OUT_OF_RANGE));
    assert!(refused(
        table.set(0, FieldId(99), number(1.0)),
        EngineError::MissingField
    ));
    assert!(refused(table.take_rows(5, 1), OUT_OF_RANGE));
}

#[test]
fn r20_grid_stores_only_filled_cells() {
    let mut grid = Grid::new();
    grid.set(0, 0, number(1.0)).unwrap();
    grid.set(9, 3, Slot::empty().with_style(StyleId(2))).unwrap();
    grid.set(5, 5, Slot::empty()).unwrap();
    assert_eq!(grid.len(), 2);
    grid.set(0, 0, Slot::empty()).unwrap();
    assert_eq!(grid.len(), 1);
    assert!(grid.get(0, 0).is_none());
}

#[test]
fn r20_grid_cells_stay_inside_the_limits() {
    let mut grid = Grid::new();
    grid.set(1_048_575, 16_383, number(1.0)).unwrap();
    assert!(refused(grid.set(1_048_576, 0, number(1.0)), OUT_OF_RANGE));
    assert!(refused(grid.set(0, 16_384, number(1.0)), OUT_OF_RANGE));
}

#[test]
fn r21_grid_only_at_a_blocks_data() {
    let grid = || Slot::new(Grid::new().into());
    let mut doc = Document::new();
    let id = doc.add_block();
    doc.set_property(id, DATA, grid()).unwrap();
    assert!(refused(doc.set_property(id, "other", grid()), NO_GRID));
    // Keys ignore case, so `Data` is the data key (R27).
    doc.set_property(id, "Data", grid()).unwrap();

    assert!(refused(Object::new().set(DATA, grid()), NO_GRID));
    assert!(refused(List::new().push(grid()), NO_GRID));
    assert!(refused(Array::new(1, 1).unwrap().set(0, 0, grid()), NO_GRID));
    let mut table = Table::new(&["A"]).unwrap();
    assert!(refused(table.push_row(vec![grid()]), NO_GRID));
    let a = table.field_id("A").unwrap();
    table.push_row(vec![Slot::empty()]).unwrap();
    assert!(refused(table.set(0, a, grid()), NO_GRID));
    assert!(refused(Grid::new().set(0, 0, grid()), NO_GRID));
}

#[test]
fn r22_every_other_kind_nests_in_every_other() {
    let inner_values = || -> Vec<Value> {
        let mut object = Object::new();
        object.set("k", number(1.0)).unwrap();
        vec![
            object.into(),
            List::from_slots([number(1.0)]).unwrap().into(),
            Array::new(1, 1).unwrap().into(),
            Table::new(&["F"]).unwrap().into(),
            Value::error(ErrorKind::Ref),
            Value::text("t"),
        ]
    };
    for inner in inner_values() {
        let slot = || Slot::new(inner.clone());
        Object::new().set("k", slot()).unwrap();
        List::new().push(slot()).unwrap();
        Array::new(1, 1).unwrap().set(0, 0, slot()).unwrap();
        Table::new(&["F"]).unwrap().push_row(vec![slot()]).unwrap();
        Grid::new().set(0, 0, slot()).unwrap();
    }
}

#[test]
fn r22_nesting_stops_at_the_depth_limit() {
    // A block is the first level, so its properties can nest 63 more.
    let value = nested_lists(MAX_DEPTH - 1);
    assert_eq!(value.depth(), MAX_DEPTH - 1);
    let mut doc = Document::new();
    let id = doc.add_block();
    doc.set_property(id, "deep", Slot::new(value.clone())).unwrap();

    let deeper: Value = List::from_slots([Slot::new(value)]).unwrap().into();
    assert_eq!(deeper.depth(), MAX_DEPTH);
    assert!(refused(
        doc.set_property(id, "deeper", Slot::new(deeper.clone())),
        TOO_DEEP
    ));
    assert!(refused(List::from_slots([Slot::new(deeper)]), TOO_DEEP));
}

#[test]
fn r22_every_container_kind_counts_one_level() {
    // An empty container is one level, so an Object chain can't pass the limit.
    let mut value: Value = Object::new().into();
    for _ in 1..MAX_DEPTH - 1 {
        let mut object = Object::new();
        object.set("k", Slot::new(value)).unwrap();
        value = object.into();
    }
    assert_eq!(value.depth(), MAX_DEPTH - 1);
    let mut doc = Document::new();
    let id = doc.add_block();
    doc.set_property(id, "deep", Slot::new(value.clone())).unwrap();
    let mut deeper = Object::new();
    deeper.set("k", Slot::new(value)).unwrap();
    assert!(refused(
        doc.set_property(id, "deeper", Slot::new(deeper.into())),
        TOO_DEEP
    ));

    for empty in [
        Value::from(Object::new()),
        List::new().into(),
        Array::new(0, 0).unwrap().into(),
        Table::new(&[]).unwrap().into(),
        Grid::new().into(),
    ] {
        assert_eq!(empty.depth(), 1, "{:?}", empty.kind());
    }
}

#[test]
fn r22_a_grid_at_data_counts_toward_the_limit() {
    // Block (1) + Grid (1) + 63 levels of lists = 65.
    let mut grid = Grid::new();
    grid.set(0, 0, Slot::new(nested_lists(MAX_DEPTH - 1))).unwrap();
    let mut doc = Document::new();
    let id = doc.add_block();
    assert!(refused(doc.set_property(id, DATA, Slot::new(grid.into())), TOO_DEEP));
}

#[test]
fn r23_array_elements_can_be_any_kind() {
    let mut array = Array::new(1, 4).unwrap();
    array.set(0, 0, number(1.0)).unwrap();
    array.set(0, 1, Slot::new(Value::text("a"))).unwrap();
    array.set(0, 2, Slot::new(Array::new(2, 2).unwrap().into())).unwrap();
    array.set(0, 3, Slot::new(Object::new().into())).unwrap();
    let kinds: Vec<_> = (0..4)
        .map(|c| array.get(0, c).unwrap().value().unwrap().kind())
        .collect();
    assert_eq!(
        kinds,
        [
            ValueKind::Literal,
            ValueKind::Literal,
            ValueKind::Array,
            ValueKind::Object
        ]
    );
}

#[test]
fn r24_values_are_shared_by_pointer() {
    let long: Vec<Slot> = (0..10_000).map(|n| number(f64::from(n))).collect();
    let list: Value = List::from_slots(long).unwrap().into();
    let copy = list.clone();
    let (Value::List(a), Value::List(b)) = (&list, &copy) else {
        panic!()
    };
    assert!(Shared::ptr_eq(a, b));

    let text = Value::text(&"x".repeat(10_000));
    let copy = text.clone();
    let (Value::Literal(Literal::Text(a)), Value::Literal(Literal::Text(b))) = (&text, &copy) else {
        panic!()
    };
    assert!(Shared::ptr_eq(a, b));
}

#[test]
fn r25_field_names_are_unique_without_case_and_not_empty() {
    let mut table = Table::new(&["Total"]).unwrap();
    assert!(refused(table.add_field("total"), EngineError::NameTaken));
    assert!(refused(Table::new(&["A", "a"]), EngineError::NameTaken));
    for name in ["", " Note", "Note ", " "] {
        assert!(refused(table.add_field(name), BAD_NAME), "{name:?}");
    }
    // Inner spaces and any other characters are fine.
    table.add_field("Unit price (€)").unwrap();
}

#[test]
fn r25_a_row_of_the_wrong_length_is_invalid_shape() {
    let mut table = Table::new(&["A", "B"]).unwrap();
    assert!(refused(table.push_row(vec![number(1.0)]), SHAPE));
    assert!(refused(table.push_row(vec![number(1.0); 3]), SHAPE));
    table.push_row(vec![number(1.0), number(2.0)]).unwrap();
}

#[test]
fn r26_a_list_can_be_empty_and_any_item_may_be_empty() {
    // An Empty item is allowed, and numbering never skips.
    assert!(List::new().is_empty());
    assert!(List::from_slots([]).unwrap().is_empty());
    let mut list = List::from_slots([number(1.0), Slot::empty(), number(3.0)]).unwrap();
    assert_eq!(list.len(), 3);
    list.push(Slot::empty()).unwrap();
    list.set(0, Slot::empty()).unwrap();
    assert_eq!(list.len(), 4);
    // Removing item 2 makes item 3 the new item 2.
    list.remove(1).unwrap();
    assert!(matches!(list.get(1).and_then(Slot::value), Some(Value::Literal(Literal::Number(n))) if *n == 3.0));
    assert_eq!(list.len(), 3);
}

#[test]
fn r26_a_formula_list_item_that_is_empty_reads_as_empty() {
    // A List read as a value keeps an Empty formula result.
    let mut s = super::recalc::Sheet::new();
    let notes = s.doc.add_block();
    s.doc.set_block_name(notes, "Notes").unwrap();
    let items = Address::block(notes).then(Step::Key(s.doc.keys.intern("items")));
    let formula = s
        .doc
        .compile("=Sheet!Q9", &items.clone().then(Step::Item(0)), &s.functions)
        .unwrap();
    let list = List::from_slots([Slot::from(formula), number(2.0)]).unwrap();
    s.doc
        .set_property(notes, "items", Slot::new(Value::from(list)))
        .unwrap();
    s.recalc();
    let Value::List(read) = s.doc.result(&items).unwrap().value else {
        panic!("a List")
    };
    assert_eq!(read.len(), 2);
    assert!(read.get(0).and_then(Slot::value).is_some_and(Value::is_empty));
}

#[test]
fn r27_object_keys_keep_their_order() {
    let mut object = Object::new();
    for key in ["zeta", "alpha", "Mid", "_b"] {
        object.set(key, number(1.0)).unwrap();
    }
    object.set("alpha", number(2.0)).unwrap();
    object.remove("Mid").unwrap();
    object.set("mid", number(3.0)).unwrap();
    // A key in another spelling stays where it was, with its first spelling.
    object.set("ZETA", number(4.0)).unwrap();
    assert_eq!(object.keys().collect::<Vec<_>>(), ["zeta", "alpha", "_b", "mid"]);
}

#[test]
fn r27_object_keys_ignore_case() {
    let mut object = Object::new();
    object.set("Total", number(1.0)).unwrap();
    assert!(object.get("TOTAL").is_some());
    assert!(object.get("total").is_some());
    assert!(object.remove("TOTAL").is_some());
    assert!(object.is_empty());
}

#[test]
fn r27_a_key_in_another_spelling_is_the_same_key() {
    let mut object = Object::new();
    object.set("data", number(1.0)).unwrap();
    let old = object.set("Data", number(2.0)).unwrap().unwrap();
    assert!(matches!(old.value(), Some(Value::Literal(Literal::Number(n))) if *n == 1.0));
    assert_eq!(object.keys().collect::<Vec<_>>(), ["data"]);
    assert!(matches!(object.get("DATA").unwrap().value(), Some(Value::Literal(Literal::Number(n))) if *n == 2.0));

    let mut unicode = Object::new();
    unicode.set("Ünï", number(1.0)).unwrap();
    unicode.set("ünï", number(2.0)).unwrap();
    assert_eq!(unicode.keys().collect::<Vec<_>>(), ["Ünï"]);
}

#[test]
fn r27_a_block_keeps_the_first_spelling_of_a_key() {
    let mut doc = Document::new();
    let id = doc.add_block();
    doc.set_property(id, "data", Slot::new(Grid::new().into())).unwrap();
    doc.set_property(id, "Data", Slot::new(Grid::new().into())).unwrap();
    assert_eq!(doc.block(id).unwrap().object().keys().collect::<Vec<_>>(), ["data"]);
}

#[test]
fn r22_depth_follows_overwrites_of_the_deepest_element() {
    // nested_lists(n) is n levels deep, so an element holding it makes n + 1.
    let mut array = Array::new(2, 2).unwrap();
    array.set(0, 0, Slot::new(nested_lists(3))).unwrap();
    array.set(1, 1, Slot::new(nested_lists(2))).unwrap();
    assert_eq!(array.depth(), 4);
    // Overwriting the deepest cell with a Number leaves the next deepest.
    array.set(0, 0, number(1.0)).unwrap();
    assert_eq!(array.depth(), 3);
    // Clearing it leaves a gap; the Number's level no longer counts either.
    array.set(1, 1, Slot::empty()).unwrap();
    assert_eq!(array.depth(), 1);
    array.set(0, 0, Slot::empty()).unwrap();
    assert_eq!(array.depth(), 1);
    // Two cells at the same depth: removing one keeps it.
    array.set(0, 1, Slot::new(nested_lists(5))).unwrap();
    array.set(1, 0, Slot::new(nested_lists(5))).unwrap();
    array.set(0, 1, number(2.0)).unwrap();
    assert_eq!(array.depth(), 6);

    let mut list = List::from_slots([Slot::new(nested_lists(4)), number(1.0)]).unwrap();
    assert_eq!(list.depth(), 5);
    list.insert(1, Slot::new(nested_lists(2))).unwrap();
    list.set(0, number(3.0)).unwrap();
    assert_eq!(list.depth(), 3);
    list.remove(1);
    assert_eq!(list.depth(), 1);
    list.set(0, Slot::new(nested_lists(6))).unwrap();
    assert_eq!(list.depth(), 7);
}

#[test]
fn r22_overwriting_every_element_grows_linearly() {
    // Before each overwrite recounted every stored element, so this
    // took minutes; now each one costs the same however full the Array is.
    let side = 256;
    let mut array = Array::new(side, side).unwrap();
    let mut list = List::new();
    for row in 0..side {
        for column in 0..side {
            array.set(row, column, number(1.0)).unwrap();
            list.push(number(1.0)).unwrap();
        }
    }
    let start = std::time::Instant::now();
    for row in 0..side {
        for column in 0..side {
            array.set(row, column, number(2.0)).unwrap();
            list.set(row * side + column, number(2.0)).unwrap();
        }
    }
    super::timing::within(start, 5000, "overwrites");
    assert_eq!((array.depth(), list.depth()), (1, 1));
}

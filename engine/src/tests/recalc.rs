//! R80–R82, R33, R45, R58, R90: the dependency graph and recalculation. The
//! functions here are made up for the tests (R59): `TESTSUM`, `TESTIF`,
//! `TESTALL`, `TESTNOT`, `TESTSEQ`, `TESTSPILL`, `TESTNOW`, `TESTFAIL`, `TESTNOCODE`,
//! `TESTISREF` and `TESTISFORMULA`, which only inspect their argument (R148),
//! and the lookups in `lookup_functions.rs`.

use std::collections::BTreeSet;

use super::{AddressOf, PushRow, RemoveProperty};
use crate::conditions::Conditions;
use crate::document::DATA;
use crate::eval::Inspected;
use crate::functions::Body;
use crate::graph::Dependent;
use crate::shared::Shared;
use crate::*;

/// Adds the numbers among its arguments' values; the first error wins.
fn testsum(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let mut total = 0.0;
    let mut error = None;
    for index in 0..call.len() {
        call.each(index, &mut |value| match value {
            Value::Literal(Literal::Number(n)) => total += n,
            Value::Error(_) if error.is_none() => error = Some(value.clone()),
            _ => {}
        })?;
    }
    Ok(error.unwrap_or(Value::number(total)))
}

/// The second argument when the first is TRUE, else the third, reading the
/// first as a condition (R136). Both are lazy. A List or Array condition
/// gives one answer per item, each from the matching item of the answer it
/// picks (R145).
fn testif(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let items = match call.conditions(0)? {
        Conditions::One(Ok(true)) => return call.value(1),
        Conditions::One(Ok(false)) => return call.value(2),
        Conditions::One(Err(error)) => return Ok(error),
        Conditions::Items(items) => items,
    };
    items.answer(|row, column, condition| match condition {
        Ok(true) => Ok(items.matching(&call.value(1)?, row, column)),
        Ok(false) => Ok(items.matching(&call.value(2)?, row, column)),
        Err(error) => Ok(error.clone()),
    })
}

/// TRUE when every condition is TRUE, reading a List or Array whole
/// (R145); the first error wins.
fn testall(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let mut all = true;
    for index in 0..call.len() {
        for condition in call.conditions(index)?.iter() {
            match condition {
                Ok(b) => all &= b,
                Err(error) => return Ok(error.clone()),
            }
        }
    }
    Ok(Value::boolean(all))
}

/// The opposite of its condition, item by item for a List or Array (R145).
fn testnot(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    match call.conditions(0)? {
        Conditions::One(Ok(b)) => Ok(Value::boolean(!b)),
        Conditions::One(Err(error)) => Ok(error),
        Conditions::Items(items) => items.answer(|_, _, condition| {
            Ok(match condition {
                Ok(b) => Value::boolean(!b),
                Err(error) => error.clone(),
            })
        }),
    }
}

/// A List of the numbers 1 to n.
fn testseq(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let n = match call.value(0)? {
        Value::Literal(Literal::Number(n)) => n as usize,
        other => return Ok(other),
    };
    Ok(Value::from(List::from_slots(
        (1..=n).map(|i| Slot::new(Value::number(i as f64))),
    )?))
}

/// Its argument, marked as spilling (R84).
fn testspill(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    call.value(0)
}

/// R141: `#N/A` with the reason `not_found`, about argument 1, carrying the
/// argument's value, or its kind when it isn't plain: how a
/// function says why.
fn testfail(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let value = call.value(0)?;
    Ok(call
        .fail(ErrorKind::NotAvailable, "not_found")
        .argument(1)
        .received(&value)
        .with(value)
        .into())
}

/// Always 1, marked as volatile (R58).
fn testnow(_: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    Ok(Value::number(1.0))
}

/// R148: whether the argument is a reference, looked at without its value.
fn testisref(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    Ok(Value::boolean(call.inspect(0)?.is_reference()))
}

/// R148: whether the argument's slot holds a formula.
fn testisformula(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    Ok(Value::boolean(matches!(
        call.inspect(0)?,
        Inspected::Slot { formula: true } | Inspected::Range { formula: true }
    )))
}

pub(crate) fn functions() -> Functions {
    let mut functions = Functions::new();
    let reference = Param {
        takes: Takes::Reference,
        timing: Timing::Eager,
    };
    let lazy = Param {
        takes: Takes::Value,
        timing: Timing::Lazy,
    };
    let define = |functions: &mut Functions, name: &str, definition: Definition| {
        functions.define(name, definition).unwrap();
    };
    define(
        &mut functions,
        "TESTSUM",
        Definition {
            min: 1,
            params: vec![reference],
            body: Some(testsum),
            ..Definition::default()
        },
    );
    define(
        &mut functions,
        "TESTIF",
        Definition {
            min: 3,
            max: Some(3),
            params: vec![Param::default(), lazy, lazy],
            body: Some(testif),
            ..Definition::default()
        },
    );
    define(
        &mut functions,
        "TESTALL",
        Definition {
            min: 1,
            body: Some(testall),
            ..Definition::default()
        },
    );
    define(
        &mut functions,
        "TESTNOT",
        Definition {
            min: 1,
            max: Some(1),
            body: Some(testnot),
            ..Definition::default()
        },
    );
    define(
        &mut functions,
        "TESTSEQ",
        Definition {
            min: 1,
            max: Some(1),
            body: Some(testseq),
            ..Definition::default()
        },
    );
    define(
        &mut functions,
        "TESTSPILL",
        Definition {
            min: 1,
            max: Some(1),
            spills: true,
            body: Some(testspill),
            ..Definition::default()
        },
    );
    define(
        &mut functions,
        "TESTNOW",
        Definition {
            max: Some(0),
            volatile: true,
            body: Some(testnow),
            ..Definition::default()
        },
    );
    define(
        &mut functions,
        "TESTFAIL",
        Definition {
            min: 1,
            max: Some(1),
            body: Some(testfail),
            ..Definition::default()
        },
    );
    functions.register("TESTNOCODE", 0, None).unwrap();
    super::lookup_functions::define(&mut functions);
    let inspect = Param {
        takes: Takes::Inspect,
        timing: Timing::Eager,
    };
    for (name, body) in [("TESTISREF", testisref as Body), ("TESTISFORMULA", testisformula)] {
        functions
            .define(
                name,
                Definition {
                    min: 1,
                    max: Some(1),
                    params: vec![inspect],
                    body: Some(body),
                    ..Definition::default()
                },
            )
            .unwrap();
    }
    functions
}

/// A document with one block, `Sheet`, whose `data` is a Grid.
pub(crate) struct Sheet {
    pub(crate) doc: Document,
    pub(crate) functions: Functions,
    pub(crate) sheet: BlockId,
}

impl Sheet {
    pub(crate) fn new() -> Sheet {
        Sheet::with(Document::new())
    }

    /// `Sheet` added to a document.
    pub(crate) fn with(mut doc: Document) -> Sheet {
        let sheet = doc.add_block();
        doc.set_block_name(sheet, "Sheet").unwrap();
        doc.set_property(sheet, DATA, Slot::new(Grid::new().into())).unwrap();
        Sheet {
            doc,
            functions: functions(),
            sheet,
        }
    }

    /// The address of display text, `B3` for a cell of `Sheet`.
    pub(crate) fn at(&mut self, text: &str) -> Address {
        let text = if text.contains(['!', '.', '[']) {
            text.to_string()
        } else {
            format!("Sheet!{text}")
        };
        self.doc.address(&text).unwrap_or_else(|e| panic!("{text}: {e:?}"))
    }

    /// A slot from what a person types: a formula, a number, text, or
    /// nothing.
    pub(crate) fn slot(&mut self, input: &str, at: &Address) -> Slot {
        if input.starts_with('=') {
            let formula = self
                .doc
                .compile(input, at, &self.functions)
                .unwrap_or_else(|e| panic!("{input}: {e:?}"));
            Slot::from(formula)
        } else if input.is_empty() {
            Slot::empty()
        } else if let Ok(n) = input.parse::<f64>() {
            Slot::new(Value::number(n))
        } else {
            Slot::new(Value::text(input))
        }
    }

    pub(crate) fn put(&mut self, text: &str, input: &str) {
        let at = self.at(text);
        let slot = self.slot(input, &at);
        self.doc.set_slot(&at, slot).unwrap();
    }

    pub(crate) fn put_value(&mut self, text: &str, value: Value) {
        let at = self.at(text);
        self.doc.set_slot(&at, Slot::new(value)).unwrap();
    }

    pub(crate) fn recalc(&mut self) -> Recalculated {
        self.doc.recalc(&self.functions)
    }

    /// The slots a recalculation went through, as display text.
    pub(crate) fn recalculated(&mut self) -> Vec<String> {
        let report = self.recalc();
        assert!(report.done);
        report
            .formulas
            .iter()
            .map(|at| self.doc.address_text(at).unwrap())
            .collect()
    }

    pub(crate) fn computed(&mut self, text: &str) -> Computed {
        let at = self.at(text);
        self.doc.result(&at).unwrap()
    }

    pub(crate) fn value(&mut self, text: &str) -> Value {
        self.computed(text).value
    }

    pub(crate) fn answer(&mut self, text: &str) -> Result<Value, EngineError> {
        let at = self.at(text);
        self.doc.result(&at).map(|computed| computed.value)
    }

    pub(crate) fn number(&mut self, text: &str) -> f64 {
        match self.value(text) {
            Value::Literal(Literal::Number(n)) => n,
            other => panic!("{text}: {other:?}"),
        }
    }

    pub(crate) fn error(&mut self, text: &str) -> ErrorValue {
        match self.value(text) {
            Value::Error(error) => (*error).clone(),
            other => panic!("{text}: {other:?}"),
        }
    }

    pub(crate) fn addresses(&mut self, texts: &[&str]) -> Shared<[Address]> {
        texts.iter().map(|text| self.at(text)).collect()
    }
}

pub(crate) fn text_of(value: &Value) -> String {
    match value {
        Value::Literal(Literal::Text(text)) => text.to_string(),
        other => panic!("{other:?}"),
    }
}

// --- R80: the graph -----------------------------------------------------------

#[test]
fn r80_the_graph_maps_a_slot_to_the_formulas_that_read_it() {
    let mut s = Sheet::new();
    s.put("A1", "1");
    s.put("C1", "=A1+B1");
    s.put("D1", "=5");
    s.recalc();
    let a1 = s.at("A1");
    let readers = s.doc.dependents(&a1);
    assert_eq!(readers, BTreeSet::from([Dependent::Formula(s.at("C1"))]));
    let b1 = s.at("B1");
    assert_eq!(s.doc.dependents(&b1).len(), 1, "a blank cell has readers too");
    let d1 = s.at("D1");
    assert!(s.doc.dependents(&d1).is_empty());
}

#[test]
fn r80_an_edit_recalculates_exactly_the_slots_it_affects_in_order() {
    let mut s = Sheet::new();
    s.put("A1", "1");
    // Placed out of order: C1 reads B1, which reads A1.
    s.put("C1", "=B1+1");
    s.put("B1", "=A1*2");
    s.put("D1", "=5");
    s.put("E1", "=D1");
    s.recalc();
    assert_eq!(s.number("C1"), 3.0);
    s.put("A1", "10");
    assert_eq!(s.recalculated(), ["Sheet!B1", "Sheet!C1"]);
    assert_eq!(s.number("C1"), 21.0);
    // Nothing changed, nothing recalculates.
    assert!(s.recalculated().is_empty());
}

#[test]
fn r80_the_first_recalculation_calculates_everything() {
    let mut s = Sheet::new();
    s.put("A1", "2");
    s.put("B1", "=A1*A1");
    assert!(s.computed("B1").stale, "not calculated yet");
    assert_eq!(s.recalculated(), ["Sheet!B1"]);
    assert_eq!(s.number("B1"), 4.0);
    assert!(!s.computed("B1").stale);
}

#[test]
fn r80_a_missing_key_recalculates_when_it_appears() {
    let mut s = Sheet::new();
    let chart = s.doc.add_block();
    s.doc.set_block_name(chart, "Chart1").unwrap();
    s.put("A1", "=Chart1.size*2");
    s.recalc();
    assert_eq!(s.error("A1").kind, ErrorKind::Ref);
    s.doc
        .set_property(chart, "size", Slot::new(Value::number(4.0)))
        .unwrap();
    assert_eq!(s.recalculated(), ["Sheet!A1"]);
    assert_eq!(s.number("A1"), 8.0);
    s.doc.remove_property(chart, "size").unwrap();
    s.recalc();
    assert_eq!(s.error("A1").kind, ErrorKind::Ref);
}

#[test]
fn r80_an_unresolved_name_recalculates_when_the_name_appears() {
    let mut s = Sheet::new();
    s.put("A1", "=Later!B2+1");
    s.recalc();
    assert_eq!(s.error("A1").kind, ErrorKind::Name);
    let mut grid = Grid::new();
    grid.set(1, 1, Slot::new(Value::number(41.0))).unwrap();
    let later = s.doc.add_block();
    s.doc.set_property(later, DATA, Slot::new(grid.into())).unwrap();
    s.recalc();
    // Naming the block binds the reference (R55), and it recalculates.
    s.doc.set_block_name(later, "Later").unwrap();
    assert_eq!(s.recalculated(), ["Sheet!A1"]);
    assert_eq!(s.number("A1"), 42.0);
}

#[test]
fn r80_removing_a_block_makes_its_readers_ref() {
    let mut s = Sheet::new();
    let other = s.doc.add_block();
    s.doc.set_block_name(other, "Other").unwrap();
    s.doc.set_property(other, "x", Slot::new(Value::number(3.0))).unwrap();
    s.put("A1", "=Other.x");
    s.recalc();
    assert_eq!(s.number("A1"), 3.0);
    s.doc.remove_block(other).unwrap();
    assert_eq!(s.recalculated(), ["Sheet!A1"]);
    assert_eq!(s.error("A1").kind, ErrorKind::Ref);
}

#[test]
fn r80_named_items_are_followed_and_their_edits_recalculate() {
    let mut s = Sheet::new();
    let a1 = s.at("A1");
    s.put("A1", "5");
    let rate = s.doc.add_named_item("Rate", Slot::new(Value::number(2.0))).unwrap();
    s.doc.add_named_reference("Base", a1).unwrap();
    s.put("B1", "=Base*Rate");
    s.recalc();
    assert_eq!(s.number("B1"), 10.0);
    s.put("A1", "6");
    assert_eq!(s.recalculated(), ["Sheet!B1"]);
    s.doc
        .set_slot(&Address::name(rate), Slot::new(Value::number(3.0)))
        .unwrap();
    assert_eq!(s.recalculated(), ["Sheet!B1"]);
    assert_eq!(s.number("B1"), 18.0);
    s.doc.remove_named_item(rate).unwrap();
    s.recalc();
    assert_eq!(s.error("B1").kind, ErrorKind::Ref);
}

#[test]
fn r80_a_formula_in_any_slot_is_recalculated() {
    let mut s = Sheet::new();
    s.put("A1", "4");
    let notes = s.doc.add_block();
    s.doc.set_block_name(notes, "Notes").unwrap();
    let at = s.at("Sheet!A1");
    let total = Address::block(notes).then(Step::Key(s.doc.keys.intern("total")));
    let formula = s.doc.compile("=Sheet!A1*10", &total, &s.functions).unwrap();
    s.doc.set_property(notes, "total", Slot::from(formula)).unwrap();
    s.put("B1", "=Notes.total+1");
    s.recalc();
    assert_eq!(s.doc.result(&total).unwrap().value.kind(), ValueKind::Literal);
    assert_eq!(s.number("B1"), 41.0);
    s.doc.set_slot(&at, Slot::new(Value::number(1.0))).unwrap();
    assert_eq!(s.recalculated(), ["Notes.total", "Sheet!B1"]);
    assert_eq!(s.number("B1"), 11.0);
}

#[test]
fn r80_line_changes_file_the_graph_again() {
    let mut s = Sheet::new();
    s.put("A1", "1");
    s.put("A2", "=A1+1");
    s.recalc();
    s.doc
        .shift_lines(s.sheet, Axis::Rows, LineShift::Insert { at: 0, count: 1 })
        .unwrap();
    s.recalc();
    assert_eq!(s.number("A3"), 2.0);
    s.put("A2", "5");
    assert_eq!(s.recalculated(), ["Sheet!A3"]);
    assert_eq!(s.number("A3"), 6.0);
}

// --- R81: ranges under slices ----------------------------------------------

#[test]
fn r81_ranges_are_filed_under_the_slices_they_cover() {
    let mut s = Sheet::new();
    s.put("C1", "=TESTSUM(B1:B2000)");
    s.put("D1", "=TESTSUM(B3000:B3001)");
    s.recalc();
    // B1500 is in the second slice of column B, inside C1's range only.
    let b1500 = s.at("B1500");
    assert_eq!(
        s.doc.dependents(&b1500),
        BTreeSet::from([Dependent::Formula(s.at("C1"))])
    );
    s.put("B1500", "7");
    assert_eq!(s.recalculated(), ["Sheet!C1"]);
    assert_eq!(s.number("C1"), 7.0);
    // A cell of a slice the range covers, outside the range, reaches nothing.
    s.put("B2010", "1");
    assert!(s.recalculated().is_empty());
    s.put("A1500", "1");
    assert!(s.recalculated().is_empty());
    s.put("B3001", "2");
    assert_eq!(s.recalculated(), ["Sheet!D1"]);
}

#[test]
fn r81_whole_columns_and_rows_are_ranges_too() {
    let mut s = Sheet::new();
    s.put("C1", "=TESTSUM(B:B)");
    s.put("D1", "=TESTSUM(5:5)");
    s.recalc();
    s.put("B1000000", "3");
    assert_eq!(s.recalculated(), ["Sheet!C1"]);
    s.put("XFD5", "4");
    assert_eq!(s.recalculated(), ["Sheet!D1"]);
    assert_eq!(s.number("C1"), 3.0);
    assert_eq!(s.number("D1"), 4.0);
}

#[test]
fn r81_list_array_and_table_ranges_are_filed_by_position() {
    let mut s = Sheet::new();
    let data = s.doc.keys.intern(DATA);
    let series = s.doc.add_block();
    s.doc.set_block_name(series, "Series").unwrap();
    let list = List::from_slots((1..=5).map(|n| Slot::new(Value::number(f64::from(n))))).unwrap();
    s.doc.set_property(series, DATA, Slot::new(list.into())).unwrap();
    let orders = s.doc.add_block();
    s.doc.set_block_name(orders, "Orders").unwrap();
    let mut table = Table::new(&["Name", "Price"]).unwrap();
    for price in [2.0, 5.0, 3.0] {
        table
            .push_row(vec![Slot::new(Value::text("x")), Slot::new(Value::number(price))])
            .unwrap();
    }
    let price = table.field_id("Price").unwrap();
    s.doc.set_property(orders, DATA, Slot::new(table.into())).unwrap();
    s.put("A1", "=TESTSUM(Series[2:3])");
    s.put("A2", "=TESTSUM(Orders[Price][1:2])");
    s.recalc();
    assert_eq!(s.number("A1"), 5.0);
    assert_eq!(s.number("A2"), 7.0);
    let item = |n| Address::block(series).then(Step::Key(data)).then(Step::Item(n));
    s.doc.set_slot(&item(4), Slot::new(Value::number(50.0))).unwrap();
    assert!(s.recalculated().is_empty(), "item 5 is outside Series[2:3]");
    s.doc.set_slot(&item(1), Slot::new(Value::number(20.0))).unwrap();
    assert_eq!(s.recalculated(), ["Sheet!A1"]);
    assert_eq!(s.number("A1"), 23.0);
    let cell = |row| {
        Address::block(orders)
            .then(Step::Key(data))
            .then(Step::Field(price, row))
    };
    s.doc.set_slot(&cell(2), Slot::new(Value::number(9.0))).unwrap();
    assert!(s.recalculated().is_empty(), "row 3 is outside the range");
    s.doc.set_slot(&cell(0), Slot::new(Value::number(9.0))).unwrap();
    assert_eq!(s.recalculated(), ["Sheet!A2"]);
    assert_eq!(s.number("A2"), 14.0);
}

// --- R45: whole values ------------------------------------------------------

#[test]
fn r45_a_reference_to_a_whole_value_depends_on_everything_inside() {
    let mut s = Sheet::new();
    let data = s.doc.keys.intern(DATA);
    let series = s.doc.add_block();
    s.doc.set_block_name(series, "Series").unwrap();
    let list = List::from_slots((1..=3).map(|n| Slot::new(Value::number(f64::from(n))))).unwrap();
    s.doc.set_property(series, DATA, Slot::new(list.into())).unwrap();
    s.put("A1", "=TESTSUM(Series.data)");
    s.put("A2", "=Series[2]");
    s.recalc();
    assert_eq!(s.number("A1"), 6.0);
    let item = Address::block(series).then(Step::Key(data)).then(Step::Item(2));
    s.doc.set_slot(&item, Slot::new(Value::number(10.0))).unwrap();
    assert_eq!(s.recalculated(), ["Sheet!A1"]);
    assert_eq!(s.number("A1"), 13.0);
    // Replacing the whole List reaches readers of an item inside it.
    let list = List::from_slots([Slot::new(Value::number(7.0)), Slot::new(Value::number(8.0))]).unwrap();
    s.doc.set_property(series, DATA, Slot::new(list.into())).unwrap();
    assert_eq!(s.recalculated(), ["Sheet!A1", "Sheet!A2"]);
    assert_eq!(s.number("A2"), 8.0);
}

#[test]
fn r45_a_whole_value_reads_its_formulas_results() {
    let mut s = Sheet::new();
    let box_ = s.doc.add_block();
    s.doc.set_block_name(box_, "Box").unwrap();
    let total = Address::block(box_).then(Step::Key(s.doc.keys.intern("total")));
    let formula = s.doc.compile("=2+3", &total, &s.functions).unwrap();
    s.doc.set_property(box_, "total", Slot::from(formula)).unwrap();
    s.put("A1", "=Box");
    s.recalc();
    let Value::Object(object) = s.value("A1") else { panic!() };
    assert_eq!(
        object.get("total").and_then(Slot::value).map(Value::kind),
        Some(ValueKind::Literal)
    );
}

// --- R33, R82: results in memory --------------------------------------------

#[test]
fn r33_results_are_never_stored_as_data() {
    let mut s = Sheet::new();
    s.put("A1", "=1+1");
    s.recalc();
    let at = s.at("A1");
    let crate::reach::Reached::Slot(slot) = s.doc.reach(&at).unwrap() else {
        panic!()
    };
    assert!(slot.value().is_none() && slot.compiled().is_some());
    assert_eq!(s.number("A1"), 2.0);
}

#[test]
fn r82_results_are_always_recalculable() {
    let mut s = Sheet::new();
    s.put("A1", "3");
    s.put("A2", "=A1*A1");
    s.recalc();
    let mut copy = s.doc.clone();
    copy.calc = crate::calc::Calc::default();
    let at = s.at("A2");
    assert!(copy.result(&at).unwrap().stale);
    copy.recalc(&s.functions);
    assert!(matches!(
        copy.result(&at).unwrap().value,
        Value::Literal(Literal::Number(9.0))
    ));
}

// --- R58: volatile functions ------------------------------------------------

#[test]
fn r58_volatile_formulas_recalculate_after_every_edit() {
    let mut s = Sheet::new();
    s.put("A1", "=TESTNOW()");
    s.put("A2", "=A1+1");
    s.put("A3", "=1");
    s.recalc();
    s.put("Z9", "1");
    assert_eq!(s.recalculated(), ["Sheet!A1", "Sheet!A2"]);
}

#[test]
fn r58_volatile_formulas_recalculate_when_the_app_asks() {
    let mut s = Sheet::new();
    s.put("A1", "=TESTNOW()*2");
    s.put("A3", "=1");
    s.recalc();
    let report = s.doc.recalc_volatile(&s.functions);
    assert_eq!(report.formulas, [s.at("A1")]);
    assert!(s.recalculated().is_empty());
}

// --- R90: the time budget ---------------------------------------------------

fn wall_clock() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |elapsed| elapsed.as_secs_f64() * 1000.0)
}

// R186 replaces the timeout: a run now pauses and is kept (`slices.rs`).

#[test]
fn r90_the_budget_can_change_and_turn_off() {
    let mut s = Sheet::new();
    s.doc.set_budget(Some(Budget {
        millis: 60_000.0,
        clock: wall_clock,
    }));
    s.put("A1", "=1");
    s.put("A2", "=A1+1");
    assert!(s.recalc().done);
    s.doc.set_budget(None);
    s.put("A1", "=2");
    assert!(s.recalc().done);
    assert_eq!(s.number("A2"), 3.0);
}

// --- R56: shared formulas -----------------------------------------------------

#[test]
fn r56_a_shared_formula_has_one_tree_and_a_result_for_each_slot() {
    let mut s = Sheet::new();
    for row in 1..=3 {
        s.put(&format!("A{row}"), &row.to_string());
        s.put(&format!("B{row}"), &format!("=A{row}*2"));
    }
    s.recalc();
    let trees: Vec<Formula> = (1..=3)
        .map(|row| {
            let at = s.at(&format!("B{row}"));
            s.doc.formula_at(&at).unwrap()
        })
        .collect();
    assert!(trees[0].same_tree(&trees[1]) && trees[1].same_tree(&trees[2]));
    assert_eq!([s.number("B1"), s.number("B2"), s.number("B3")], [2.0, 4.0, 6.0]);
    s.put("A2", "10");
    assert_eq!(s.recalculated(), ["Sheet!B2"]);
}

#[test]
fn r42_results_and_spills_move_with_inserted_lines() {
    // Gate 6, bug 3.
    let mut s = Sheet::new();
    s.put("A1", "=5");
    s.put("A2", "=A1+1");
    s.put("C1", "=TESTSPILL(TESTSEQ(2))");
    s.recalc();
    s.doc
        .shift_lines(
            s.sheet,
            crate::lines::Axis::Rows,
            crate::lines::LineShift::Insert { at: 0, count: 1 },
        )
        .unwrap();
    // Before the recalculation: the old results, where their cells are now,
    // stale.
    let a3 = s.computed("A3");
    assert!(matches!(a3.value, Value::Literal(Literal::Number(n)) if n == 6.0));
    assert!(a3.stale);
    assert!(s.value("A1").is_empty());
    assert_eq!(s.number("C3"), 2.0);
    assert!(s.computed("C3").stale);
    s.recalc();
    assert_eq!(s.number("A2"), 5.0);
    assert_eq!(s.number("A3"), 6.0);
    assert!(!s.computed("A3").stale);
    assert_eq!(s.number("C3"), 2.0);
    assert!(s.value("C1").is_empty());
}

#[test]
fn r80_validation_formulas_bind_when_their_name_appears() {
    // Gate 6, bug 5.
    let mut s = Sheet::new();
    let at = s.at("A1");
    let mut object = Object::new();
    object.set("allow", Slot::new(Value::text("whole"))).unwrap();
    object.set("op", Slot::new(Value::text("at_most"))).unwrap();
    object.set("value", s.slot("=Limit", &at)).unwrap();
    let rule = s.doc.add_validation(object).unwrap();
    let b2 = s.at("B2");
    s.doc
        .set_slot(&b2, Slot::new(Value::number(4.0)).with_validation(rule))
        .unwrap();
    s.recalc();
    // Before the name exists the limit is #NAME?, which doesn't fit:
    // it flags nothing (R146).
    assert_eq!(s.doc.check(&b2).unwrap().unwrap().passes, Some(true));
    let limit = s.doc.add_named_item("Limit", Slot::new(Value::number(5.0))).unwrap();
    s.recalc();
    assert_eq!(s.doc.check(&b2).unwrap().unwrap().passes, Some(true));
    // It reads the name now: changing it checks again.
    s.doc
        .set_slot(&Address::name(limit), Slot::new(Value::number(3.0)))
        .unwrap();
    s.recalc();
    assert_eq!(s.doc.check(&b2).unwrap().unwrap().passes, Some(false));
}

#[test]
fn r27_a_key_written_by_its_address_keeps_its_first_spelling() {
    // Gate 6, bug 6.
    let mut s = Sheet::new();
    let notes = s.doc.add_block();
    s.doc.set_block_name(notes, "Notes").unwrap();
    let total = Address::block(notes).then(Step::Key(s.doc.keys.intern("TotalSales")));
    s.doc.set_slot(&total, Slot::new(Value::number(1.0))).unwrap();
    let object = s.doc.block(notes).unwrap().object();
    assert!(
        object.keys().any(|key| key == "TotalSales"),
        "{:?}",
        object.keys().collect::<Vec<_>>()
    );
}

#[test]
fn r80_both_branches_of_a_lazy_argument_are_dependencies() {
    // Gate 6: dependencies are fixed by the formula's text, as in Excel.
    let mut s = Sheet::new();
    s.put("A1", "=TESTIF(TRUE,1,A1)");
    s.recalc();
    assert_eq!(s.error("A1").kind, ErrorKind::Cycle);
}

#[test]
fn r83_a_long_loop_shares_one_list() {
    // Gate 6, bug 4: every member points at the same list.
    let mut s = Sheet::new();
    let n = 2000;
    for row in 1..=n {
        let next = if row == n { 1 } else { row + 1 };
        s.put(&format!("A{row}"), &format!("=A{next}"));
    }
    s.recalc();
    let (first, last) = (s.error("A1"), s.error(&format!("A{n}")));
    assert_eq!(first.addresses.len(), n);
    assert!(Shared::ptr_eq(&first.addresses, &last.addresses));
}

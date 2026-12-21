//! R84, R85: spills. Nothing spills by itself; a spilling function's result
//! is laid over the cells next to the formula's cell, never stored in them,
//! and never overwrites anything.

use super::recalc::Sheet;
use crate::*;

#[test]
fn r84_nothing_spills_by_itself() {
    let mut s = Sheet::new();
    s.put("B2", "=TESTSEQ(3)");
    s.recalc();
    let Value::List(list) = s.value("B2") else { panic!() };
    assert_eq!(list.len(), 3);
    assert!(s.value("B3").is_empty());
}

#[test]
fn r84_a_list_spills_down_one_column() {
    let mut s = Sheet::new();
    s.put("B2", "=TESTSPILL(TESTSEQ(3))");
    s.recalc();
    // The formula's slot keeps the whole value (R84).
    assert!(matches!(s.value("B2"), Value::List(_)));
    assert_eq!(s.number("B3"), 2.0);
    assert_eq!(s.number("B4"), 3.0);
    assert!(s.value("B5").is_empty());
    assert!(s.value("C2").is_empty());
    // Never stored in those slots.
    let b3 = s.at("B3");
    assert!(matches!(s.doc.reach(&b3).unwrap(), crate::reach::Reached::Blank));
}

#[test]
fn r84_an_array_spills_as_its_rectangle() {
    let mut s = Sheet::new();
    s.put("B2", "=TESTSPILL({1,2;3,4})");
    s.recalc();
    assert_eq!(s.number("C2"), 2.0);
    assert_eq!(s.number("B3"), 3.0);
    assert_eq!(s.number("C3"), 4.0);
    assert!(s.value("D2").is_empty());
}

#[test]
fn r84_readers_of_spilled_cells_recalculate_with_the_spill() {
    let mut s = Sheet::new();
    s.put("A1", "3");
    s.put("B2", "=TESTSPILL(TESTSEQ(A1))");
    s.put("D1", "=B4*10");
    s.put("D2", "=TESTSUM(B3:B9)");
    s.recalc();
    assert_eq!(s.number("D1"), 30.0);
    assert_eq!(s.number("D2"), 5.0);
    s.put("A1", "2");
    s.recalc();
    assert_eq!(s.number("D1"), 0.0, "B4 is blank again");
    assert_eq!(s.number("D2"), 2.0);
    s.put("A1", "5");
    s.recalc();
    assert_eq!(s.number("D2"), 14.0);
    // Clearing the formula takes the spill away.
    s.put("B2", "");
    s.recalc();
    assert_eq!(s.number("D2"), 0.0);
}

#[test]
fn r85_a_spill_never_overwrites_and_names_the_blocking_slots() {
    let mut s = Sheet::new();
    s.put("B4", "9");
    s.put("B3", "=1");
    s.put("B2", "=TESTSPILL(TESTSEQ(3))");
    s.recalc();
    let error = s.error("B2");
    assert_eq!(error.kind, ErrorKind::Spill);
    assert_eq!(error.addresses, s.addresses(&["B3", "B4"]));
    assert_eq!(s.number("B4"), 9.0);
    // Clearing the cells that block it lets it spill.
    s.put("B3", "");
    s.put("B4", "");
    s.recalc();
    assert_eq!(s.number("B4"), 3.0);
    // Typing into a spilled cell blocks it again.
    s.put("B3", "x");
    s.recalc();
    assert_eq!(s.error("B2").addresses, s.addresses(&["B3"]));
    assert!(s.value("B4").is_empty());
}

#[test]
fn r85_a_cell_with_only_a_style_holds_nothing() {
    let mut s = Sheet::with(super::document_with_ids(1, 0));
    let b3 = s.at("B3");
    s.doc.set_slot(&b3, Slot::empty().with_style(StyleId(1))).unwrap();
    s.put("B2", "=TESTSPILL(TESTSEQ(2))");
    s.recalc();
    assert_eq!(s.number("B3"), 2.0);
}

#[test]
fn a_spill_outside_a_grid_cell_returns_its_value_unchanged() {
    // Only a Grid cell spills; a property keeps the whole value.
    let mut s = Sheet::new();
    let notes = s.doc.add_block();
    s.doc.set_block_name(notes, "Notes").unwrap();
    let x = Address::block(notes).then(Step::Key(s.doc.keys.intern("x")));
    let formula = s.doc.compile("=TESTSPILL(TESTSEQ(2))", &x, &s.functions).unwrap();
    s.doc.set_property(notes, "x", Slot::from(formula)).unwrap();
    s.recalc();
    let Value::List(list) = s.doc.result(&x).unwrap().value else {
        panic!("a List")
    };
    assert_eq!(list.len(), 2);
}

#[test]
fn a_cells_hash_reads_its_whole_spill() {
    let mut s = Sheet::new();
    s.put("B2", "=TESTSPILL(TESTSEQ(3))");
    s.put("D1", "=TESTSUM(B2#)");
    s.put("D2", "=B2#");
    s.put("D3", "=B9#");
    s.recalc();
    assert_eq!(s.number("D1"), 6.0);
    assert!(matches!(s.value("D2"), Value::List(_) | Value::Array(_)));
    // A cell that doesn't spill reads as #REF!.
    assert_eq!(s.error("D3").kind, ErrorKind::Ref);
    // The spill growing changes what reads it.
    s.put("B2", "=TESTSPILL(TESTSEQ(4))");
    s.recalc();
    assert_eq!(s.number("D1"), 10.0);
    // A blocked spill doesn't spill either.
    s.put("B5", "x");
    s.recalc();
    assert_eq!(s.error("D1").kind, ErrorKind::Ref);
    // The text reads back, and `#` after anything but a cell is refused.
    let at = s.at("D1");
    let formula = s.doc.compile("=TESTSUM(B2#)", &at, &s.functions).unwrap();
    assert_eq!(
        s.doc.formula_text(&formula, &at, &s.functions).unwrap(),
        "=TESTSUM(B2#)"
    );
    for text in ["=B2:B3#", "=B2##"] {
        assert_eq!(
            s.doc.compile(text, &at, &s.functions).map(|_| ()).unwrap_err(),
            EngineError::InvalidFormula,
            "{text}"
        );
    }
}

#[test]
fn a_spill_past_the_edge_or_of_nothing_is_an_error() {
    let mut s = Sheet::new();
    s.put("B1", "=TESTSPILL(TESTSEQ(0))");
    s.put("C1048576", "=TESTSPILL(TESTSEQ(2))");
    s.recalc();
    assert_eq!(s.error("B1").kind, ErrorKind::Calc);
    assert_eq!(s.error("C1048576").kind, ErrorKind::Spill);
}

#[test]
fn of_two_spills_over_one_cell_the_first_in_reading_order_is_drawn() {
    // G1 down over G2, F2 across over G2: G1 comes first, whichever is
    // calculated first.
    for order in [["G1", "F2"], ["F2", "G1"]] {
        let mut s = Sheet::new();
        for name in order {
            let formula = if name == "G1" {
                "=TESTSPILL({1;2})"
            } else {
                "=TESTSPILL({7,8})"
            };
            s.put(name, formula);
            s.recalc();
        }
        assert_eq!(s.number("G2"), 2.0, "{order:?}");
        let error = s.error("F2");
        assert_eq!(error.kind, ErrorKind::Spill);
        assert_eq!(error.addresses, s.addresses(&["G1"]));
        // When G1 stops spilling, F2 is drawn.
        s.put("G1", "");
        s.recalc();
        assert_eq!(s.number("G2"), 8.0, "{order:?}");
    }
}

#[test]
fn only_the_outermost_spill_spills() {
    // A spilling call inside a larger formula gives its value unchanged
    // `1+` works on it item by item.
    let mut s = Sheet::new();
    s.put("A1", "=1+TESTSPILL(TESTSEQ(2))");
    s.put("C1", "=TESTSPILL(TESTSPILL(TESTSEQ(2)))");
    s.recalc();
    let Value::List(list) = s.value("A1") else {
        panic!("a List")
    };
    assert_eq!(list.len(), 2);
    assert!(s.value("A2").is_empty(), "nothing spills from A1");
    assert_eq!(s.number("C2"), 2.0, "the outer call spills");
}

#[test]
fn a_range_over_a_spills_own_cell_reads_its_first_element() {
    let mut s = Sheet::new();
    s.put("B2", "=TESTSPILL(TESTSEQ(3))");
    s.put("D1", "=TESTSUM(B2:B4)");
    s.put("D2", "=TESTSUM(A1:C3)");
    s.recalc();
    assert_eq!(s.number("D1"), 6.0);
    assert_eq!(s.number("D2"), 3.0);
}

#[test]
fn r81_readers_of_a_spills_readers_recalculate_in_order() {
    // Gate 6, bug 1: B1 reads the spill; D7 reads B1.
    let mut s = Sheet::new();
    s.put("C5", "=TESTSPILL(TESTSEQ(2))");
    s.put("B1", "=C6");
    s.put("D7", "=B1+1");
    let report = s.recalc();
    assert!(report.done);
    assert_eq!(s.number("B1"), 2.0);
    assert_eq!(s.number("D7"), 3.0);
    assert!(!s.computed("D7").stale);
}

#[test]
fn r85_blockers_are_looked_at_before_other_spills() {
    // Gate 6, bug 2: the same answer after edits as from scratch.
    let mut s = Sheet::new();
    s.put("A9", "=TESTSPILL(TESTSEQ(2))");
    s.recalc();
    s.put("A8", "=TESTSPILL(TESTSEQ(3))");
    s.recalc();
    let error = s.error("A8");
    assert_eq!(error.kind, ErrorKind::Spill);
    assert_eq!(error.addresses, s.addresses(&["A9"]));
    let mut fresh = Sheet::new();
    fresh.put("A9", "=TESTSPILL(TESTSEQ(2))");
    fresh.put("A8", "=TESTSPILL(TESTSEQ(3))");
    fresh.recalc();
    assert_eq!(fresh.error("A8"), error);
}

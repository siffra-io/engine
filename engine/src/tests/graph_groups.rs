//! R135: filled formulas are filed as groups, and a lookup gives only the
//! members that read the cell.

use std::collections::BTreeSet;

use crate::graph::Dependent;

use super::recalc::Sheet;

fn readers(s: &mut Sheet, cell: &str) -> Vec<String> {
    let at = s.at(cell);
    let found: BTreeSet<Dependent> = s.doc.dependents(&at);
    found
        .iter()
        .map(|who| s.doc.address_text(who.address()).unwrap())
        .collect()
}

fn grouped(s: &Sheet) -> (usize, usize) {
    let (_, groups, grouped, _, _) = s.doc.calc.graph.summary();
    (groups, grouped)
}

#[test]
fn a_sliding_fill_is_one_group_and_a_lookup_narrows_it() {
    // C1:C4 each read the B cell beside them and the one below: B2 is read
    // by C1 and C2 only, not the whole group (the TACO-Lens example).
    let mut s = Sheet::new();
    for row in 1..=4 {
        s.put(&format!("C{row}"), &format!("=TESTSUM(B{row}:B{})", row + 1));
    }
    s.recalc();
    assert_eq!(grouped(&s), (1, 4));
    assert_eq!(readers(&mut s, "B2"), ["Sheet!C1", "Sheet!C2"]);
    assert_eq!(readers(&mut s, "B5"), ["Sheet!C4"]);
    assert!(readers(&mut s, "B6").is_empty());
}

#[test]
fn running_totals_every_other_row_and_across_a_row_group_too() {
    let mut s = Sheet::new();
    for row in 1..=6 {
        s.put(&format!("B{row}"), &format!("=TESTSUM($A$1:A{row})"));
    }
    // Every other row: one group with a step of 2.
    for row in [1, 3, 5, 7] {
        s.put(&format!("D{row}"), &format!("=C{row}*2"));
    }
    // Across a row.
    for column in ["F", "G", "H"] {
        s.put(&format!("{column}1"), &format!("={column}2+1"));
    }
    s.recalc();
    assert_eq!(grouped(&s), (3, 13));
    assert_eq!(readers(&mut s, "A4").len(), 3, "B4, B5 and B6 read A4");
    assert_eq!(readers(&mut s, "C5"), ["Sheet!D5"]);
    assert_eq!(readers(&mut s, "G2"), ["Sheet!G1"]);
}

#[test]
fn a_lone_formula_is_plain_and_a_group_shrinks_back_to_plain() {
    let mut s = Sheet::new();
    s.put("B1", "=A1+1");
    s.recalc();
    assert_eq!(grouped(&s), (0, 0));
    // Typing the next row of the fill makes a group of two.
    s.put("B2", "=A2+1");
    s.recalc();
    assert_eq!(grouped(&s), (1, 2));
    s.put("B3", "=A3+1");
    s.recalc();
    assert_eq!(grouped(&s), (1, 3));
    // An odd one out in the middle leaves a hole; it is a plain formula.
    s.put("B2", "=A1*5");
    s.recalc();
    assert_eq!(grouped(&s), (1, 2));
    assert_eq!(readers(&mut s, "A1"), ["Sheet!B1", "Sheet!B2"]);
    assert!(readers(&mut s, "A2").is_empty());
    // Put back, it fills the hole.
    s.put("B2", "=A2+1");
    s.recalc();
    assert_eq!(grouped(&s), (1, 3));
    assert_eq!(readers(&mut s, "A2"), ["Sheet!B2"]);
    // Down to one member: plain again.
    s.put("B3", "");
    s.put("B2", "");
    s.recalc();
    assert_eq!(grouped(&s), (0, 0));
    assert_eq!(readers(&mut s, "A1"), ["Sheet!B1"]);
}

#[test]
fn a_value_that_comes_out_the_same_stops_the_recalculation() {
    let mut s = Sheet::new();
    s.put("A1", "1");
    s.put("B1", "=TESTIF(A1>0, 7, 7)");
    s.put("C1", "=B1+1");
    s.put("D1", "=C1+1");
    s.recalc();
    s.put("A1", "2");
    // B1 recalculates and is still 7: C1 and D1 don't.
    assert_eq!(s.recalculated(), ["Sheet!B1"]);
    assert_eq!(s.number("D1"), 9.0);
}

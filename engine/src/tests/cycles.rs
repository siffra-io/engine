//! R83, R50: cycles. Strongly connected groups are found, every slot in a
//! loop shows `#CYCLE!` naming them all, and a slot outside reading a looping
//! slot gets that slot's value.

use super::recalc::Sheet;
use crate::*;

#[test]
fn r83_every_slot_in_a_loop_shows_cycle_and_lists_them_all() {
    let mut s = Sheet::new();
    s.put("A1", "=B1");
    s.put("B1", "=C1+1");
    s.put("C1", "=A1*2");
    s.recalc();
    let all = s.addresses(&["A1", "B1", "C1"]);
    for (name, at) in ["A1", "B1", "C1"].into_iter().zip(all.iter()) {
        let error = s.error(name);
        assert_eq!(error.kind, ErrorKind::Cycle);
        assert_eq!(error.addresses, all);
        assert_eq!(error.origin.as_ref(), Some(at));
    }
}

#[test]
fn r83_strongly_connected_groups_not_only_the_first_loop() {
    let mut s = Sheet::new();
    // Two loops through B1: A1 and B1, and B1 and C1. One group of three.
    s.put("A1", "=B1");
    s.put("B1", "=A1+C1");
    s.put("C1", "=B1");
    // D1 reads the group but is not in it.
    s.put("D1", "=C1");
    s.recalc();
    let group = s.addresses(&["A1", "B1", "C1"]);
    for name in ["A1", "B1", "C1"] {
        assert_eq!(s.error(name).addresses, group, "{name}");
    }
    // R83: a slot reading a looping slot from outside gets that slot's value.
    let d1 = s.error("D1");
    assert_eq!(d1.kind, ErrorKind::Cycle);
    assert_eq!(d1.addresses, group);
    assert_eq!(d1.origin, Some(s.at("C1")));
}

#[test]
fn r83_a_slot_that_reads_itself_is_a_loop() {
    let mut s = Sheet::new();
    s.put("A1", "=A1+1");
    s.put("B2", "=TESTSUM(B1:B3)");
    s.recalc();
    assert_eq!(s.error("A1").addresses, s.addresses(&["A1"]));
    assert_eq!(s.error("B2").addresses, s.addresses(&["B2"]));
}

#[test]
fn r83_breaking_the_loop_recalculates_it() {
    let mut s = Sheet::new();
    s.put("A1", "=B1");
    s.put("B1", "=A1+1");
    s.recalc();
    assert_eq!(s.error("B1").kind, ErrorKind::Cycle);
    s.put("A1", "5");
    assert_eq!(s.recalculated(), ["Sheet!B1"]);
    assert_eq!(s.number("B1"), 6.0);
    // And closing it again.
    s.put("A1", "=B1");
    s.recalc();
    assert_eq!(s.error("A1").kind, ErrorKind::Cycle);
}

#[test]
fn r83_loops_through_any_slot_are_caught() {
    let mut s = Sheet::new();
    let notes = s.doc.add_block();
    s.doc.set_block_name(notes, "Notes").unwrap();
    let x = Address::block(notes).then(Step::Key(s.doc.keys.intern("x")));
    let formula = s.doc.compile("=Sheet!A1", &x, &s.functions).unwrap();
    s.doc.set_property(notes, "x", Slot::from(formula)).unwrap();
    s.put("A1", "=Notes.x");
    s.recalc();
    let mut all = vec![s.at("A1"), x];
    all.sort();
    assert_eq!(*s.error("A1").addresses, *all);
}

#[test]
fn r50_named_items_in_a_loop_read_as_cycle() {
    let mut s = Sheet::new();
    let b1 = s.at("B1");
    let ping = s.doc.add_named_reference("Ping", b1).unwrap();
    let pong = s.doc.add_named_reference("Pong", Address::name(ping)).unwrap();
    // Point Ping back at Pong: a loop of named references (R50).
    if let Some(item) = s.doc.names.get_mut(&ping) {
        item.content = Named::Reference(crate::address::Reference::new(Address::name(pong)));
    }
    s.put("A1", "=Ping+1");
    s.recalc();
    assert_eq!(s.error("A1").kind, ErrorKind::Cycle);
}

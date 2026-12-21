//! R42, R50, R55, R56: ranges, unresolved names, shared trees, and formula
//! references moving with Grid inserts and deletes.

use super::formulas::{Fixture, block, fixture};
use super::{PushRow, RemoveProperty};
use crate::document::DATA;
use crate::*;

fn number(n: f64) -> Slot {
    Slot::new(Value::number(n))
}

fn rows(at: u32, count: u32) -> LineShift {
    LineShift::Insert { at, count }
}

fn delete(at: u32, count: u32) -> LineShift {
    LineShift::Delete { at, count }
}

/// Puts a compiled formula into a cell of a block's Grid, as the app would
/// through a command (step 8).
fn put(f: &mut Fixture, block: BlockId, row: u32, column: u32, text: &str) -> Address {
    let at = f.cell(block, row, column);
    let formula = f.compile(text, &at).unwrap();
    let mut grid = match f.doc.block(block).unwrap().get(DATA).and_then(Slot::value) {
        Some(Value::Grid(grid)) => (**grid).clone(),
        _ => Grid::new(),
    };
    grid.set(row, column, Slot::from(formula)).unwrap();
    f.doc.set_property(block, DATA, Slot::new(grid.into())).unwrap();
    at
}

/// The text of the formula stored at `at`.
fn shown(f: &Fixture, at: &Address) -> String {
    let formula = f.doc.formula_at(at).expect("a formula");
    f.text(&formula, at)
}

// --- Ranges (R55) -------------------------------------------------------------

#[test]
fn r55_ranges_compile_to_one_range_reference() {
    let mut f = fixture();
    let at = f.cell(f.revenue, 9, 9);
    for text in [
        "=B3:C5",
        "=$B$3:C$5",
        "=Revenue!B3:C5",
        "='Sales by region'!A1:B2",
        "=B:B",
        "=$B:D",
        "=3:3",
        "=$3:5",
        "=Revenue!B:C",
        "=Series[2:5]",
        "=Sales[2:3]",
        "=Sales[1:2][1:2]",
        "=Sales[1:2][1]",
        "=Sales[1][2:3]",
        "=Orders[Name][2:3]",
        "=Orders[Name]",
        "=Orders[Unit price]",
    ] {
        let reference = f.reference(text, &at);
        assert!(reference.range.is_some(), "{text}");
        assert_eq!(f.round_at(text, &at), text);
    }
    // Ends are put in order, as Excel does.
    assert_eq!(f.round_at("=C5:B3", &at), "=B3:C5");
    assert_eq!(f.round_at("=Series[5:2]", &at), "=Series[2:5]");
    assert_eq!(f.round_at("=D:B", &at), "=B:D");
}

#[test]
fn r55_both_ends_of_a_range_may_name_the_same_block() {
    let mut f = fixture();
    let at = f.cell(f.revenue, 9, 9);
    assert_eq!(f.round_at("=Revenue!A1:Revenue!B3", &at), "=Revenue!A1:B3");
    assert_eq!(f.round_at("=Revenue!A1:revenue!B3", &at), "=Revenue!A1:B3");
}

#[test]
fn r55_a_colon_between_anything_else_answers_invalid_formula() {
    let mut f = fixture();
    let at = f.cell(f.revenue, 9, 9);
    for text in [
        "=A1:Revenue!B3",
        "=Revenue!A1:'Sales by region'!B3",
        "=A1:TESTFN()",
        "=Series[2]:Series[3]",
        "=1:A1",
        "=A1:B",
        "=Rate:Rate",
        "=(A1):B2",
        "=Series[2:3].x",
    ] {
        assert_eq!(
            f.compile(text, &at).map(|_| ()),
            Err(EngineError::InvalidFormula),
            "{text}"
        );
    }
}

// --- Unresolved names ----------------------------------------------

#[test]
fn r55_a_name_nothing_holds_is_stored_unresolved() {
    let mut f = fixture();
    let at = f.property(f.notes, "x");
    let reference = f.reference("=Later", &at);
    assert_eq!(reference.target, Target::Unresolved("Later".into()));
    // Its steps are kept as written: keys, positions, cells and field names.
    for text in [
        "=Later!B3",
        "=Later!B3:C4",
        "=Later.total",
        "=Later[2]",
        "=Later[2:3][1]",
        "=Later[Name][3]",
        "='Not yet'!$A$1",
    ] {
        assert_eq!(f.round_at(text, &at), text);
    }
}

#[test]
fn r55_an_unresolved_name_binds_when_a_block_takes_it() {
    let mut f = fixture();
    let at = f.property(f.notes, "x");
    let formula = f.compile("=Later!B3+Later.total", &at).unwrap();
    f.doc.set_property(f.notes, "x", Slot::from(formula)).unwrap();
    let later = block(&mut f.doc, "Later", Some(Grid::new().into()));
    let bound = f.doc.formula_at(&at).unwrap();
    let references = bound.tree().references();
    assert!(references.iter().all(|r| r.target == Target::Block(later)));
    // The cell is now a cell of the block's Grid (R41).
    let data = f.doc.keys().id(DATA).unwrap();
    assert_eq!(references[0].path[0], RefStep::Key(data));
    // From then on a rename follows the id.
    f.doc.set_block_name(later, "Sooner").unwrap();
    assert_eq!(shown(&f, &at), "=Sooner!B3+Sooner.total");
}

#[test]
fn r55_an_unresolved_name_binds_when_a_named_item_takes_it() {
    let mut f = fixture();
    let at = f.property(f.notes, "x");
    let formula = f.compile("=Discount*2", &at).unwrap();
    f.doc.set_property(f.notes, "x", Slot::from(formula)).unwrap();
    let id = f.doc.add_named_item("discount", number(0.1)).unwrap();
    let bound = f.doc.formula_at(&at).unwrap();
    assert_eq!(bound.tree().references()[0].target, Target::Name(id));
    assert_eq!(shown(&f, &at), "=discount*2");
    f.doc.rename_named_item(id, "Promo").unwrap();
    assert_eq!(shown(&f, &at), "=Promo*2");
}

#[test]
fn r55_binding_types_each_step_against_the_value_there() {
    // Positions become items or elements and a field name binds to
    // its field id.
    let mut f = fixture();
    let at = f.property(f.notes, "x");
    let formula = f.compile("=Book[Name][2]+Pile[3]", &at).unwrap();
    f.doc.set_property(f.notes, "x", Slot::from(formula)).unwrap();
    let mut table = Table::new(&["Name"]).unwrap();
    table.push_row(vec![number(1.0)]).unwrap();
    let book = f.doc.add_block();
    f.doc.set_property(book, DATA, Slot::new(table.clone().into())).unwrap();
    f.doc.set_block_name(book, "Book").unwrap();
    let pile = f.doc.add_block();
    let list = List::from_slots([number(1.0)]).unwrap();
    f.doc.set_property(pile, DATA, Slot::new(list.into())).unwrap();
    f.doc.set_block_name(pile, "Pile").unwrap();
    let bound = f.doc.formula_at(&at).unwrap();
    let references = bound.tree().references();
    let name = table.field_id("Name").unwrap();
    let data = f.doc.keys().id(DATA).unwrap();
    assert_eq!(references[0].target, Target::Block(book));
    assert_eq!(references[0].path, [RefStep::Key(data), RefStep::Field(name, 1)]);
    assert_eq!(references[1].target, Target::Block(pile));
    assert_eq!(references[1].path, [RefStep::Key(data), RefStep::Item(2)]);
}

#[test]
fn r55_binding_never_refuses() {
    // Gate 5: steps that don't fit what the name holds are kept under
    // its id and written `#REF!`, until a value they fit comes.
    let mut f = fixture();
    let at = f.property(f.notes, "x");
    let formula = f.compile("=Later[Name][2]", &at).unwrap();
    f.doc.set_property(f.notes, "x", Slot::from(formula)).unwrap();
    let later = block(&mut f.doc, "Later", Some(Grid::new().into()));
    let bound = f.doc.formula_at(&at).unwrap();
    let reference = bound.tree().references()[0].clone();
    assert_eq!(reference.target, Target::Block(later));
    assert_eq!(reference.path[0], RefStep::Key(f.doc.keys.intern(DATA)));
    assert_eq!(reference.path[1], RefStep::FieldName("Name".into()));
    assert_eq!(shown(&f, &at), "=#REF!");
    // The text compiles again once Later holds a Table.
    let table = Table::new(&["Name"]).unwrap();
    f.doc.set_property(later, DATA, Slot::new(table.into())).unwrap();
    assert_eq!(shown(&f, &at), "=Later[Name][2]");
}

#[test]
fn r55_a_name_without_data_binds_like_typed_text() {
    // Gate 5: a block with nothing in `data` yet takes `[...]` as written.
    let mut f = fixture();
    let at = f.property(f.notes, "x");
    let formula = f.compile("=Later[Name][2]+Later!B3", &at).unwrap();
    f.doc.set_property(f.notes, "x", Slot::from(formula)).unwrap();
    let later = block(&mut f.doc, "Later", None);
    let references: Vec<_> = f
        .doc
        .formula_at(&at)
        .unwrap()
        .tree()
        .references()
        .into_iter()
        .cloned()
        .collect();
    assert!(
        references
            .iter()
            .all(|reference| reference.target == Target::Block(later))
    );
    assert_eq!(shown(&f, &at), "=Later[Name][2]+Later!B3");
}

// --- Sharing (R56) ------------------------------------------------------------

#[test]
fn r56_a_filled_down_formula_is_stored_once() {
    let mut f = fixture();
    let sheet = block(&mut f.doc, "Sheet", None);
    let mut grid = Grid::new();
    let mut first: Option<Formula> = None;
    for row in 0..10_000 {
        let at = f.cell(sheet, row, 1);
        let text = format!("=A{}*2+$C$1+Rate", row + 1);
        let formula = f.compile(&text, &at).unwrap();
        if let Some(first) = &first {
            assert!(first.same_tree(&formula), "row {row}");
        } else {
            first = Some(formula.clone());
        }
        grid.set(row, 1, Slot::from(formula)).unwrap();
    }
    f.doc.set_property(sheet, DATA, Slot::new(grid.into())).unwrap();
    assert_eq!(f.doc.trees().len(), 1);
    let row_500 = f.cell(sheet, 499, 1);
    assert_eq!(shown(&f, &row_500), "=A500*2+$C$1+Rate");
}

#[test]
fn r56_a_shared_tree_stays_shared_when_lines_move() {
    let mut f = fixture();
    let sheet = block(&mut f.doc, "Sheet", None);
    for row in 0..100 {
        put(&mut f, sheet, row, 1, &format!("=A{}", row + 1));
    }
    f.doc.shift_lines(sheet, Axis::Rows, rows(0, 3)).unwrap();
    assert_eq!(f.doc.trees().len(), 1);
    let at = f.cell(sheet, 3, 1);
    assert_eq!(shown(&f, &at), "=A4");
}

// --- Inserts and deletes (R42) ------------------------------------------------

#[test]
fn r42_formula_references_move_with_inserted_and_deleted_lines() {
    let mut f = fixture();
    let at = f.property(f.notes, "x");
    let formula = f.compile("=Revenue!B3+Revenue!$B$3+Revenue!B2", &at).unwrap();
    f.doc.set_property(f.notes, "x", Slot::from(formula)).unwrap();
    f.doc.shift_lines(f.revenue, Axis::Rows, rows(2, 2)).unwrap();
    assert_eq!(shown(&f, &at), "=Revenue!B5+Revenue!$B$5+Revenue!B2");
    f.doc.shift_lines(f.revenue, Axis::Columns, rows(0, 1)).unwrap();
    assert_eq!(shown(&f, &at), "=Revenue!C5+Revenue!$C$5+Revenue!C2");
    f.doc.shift_lines(f.revenue, Axis::Rows, delete(0, 1)).unwrap();
    assert_eq!(shown(&f, &at), "=Revenue!C4+Revenue!$C$4+Revenue!C1");
}

#[test]
fn r42_a_formula_that_moves_keeps_pointing_at_cells_that_dont() {
    let mut f = fixture();
    let other = block(&mut f.doc, "Other", Some(Grid::new().into()));
    let revenue = f.revenue;
    let at = put(&mut f, revenue, 4, 3, "=Other!A5+A5+Other!$A$5");
    f.doc.shift_lines(f.revenue, Axis::Rows, rows(0, 1)).unwrap();
    let moved = f.cell(f.revenue, 5, 3);
    assert!(f.doc.formula_at(&at).is_none());
    // Its own Grid's A5 moved to A6; Other's A5 stayed.
    assert_eq!(shown(&f, &moved), "=Other!A5+A6+Other!$A$5");
    let _ = other;
}

#[test]
fn r42_a_range_grows_when_lines_go_in_inside_it() {
    let mut f = fixture();
    let at = f.property(f.notes, "x");
    let formula = f
        .compile("=TESTFN(Revenue!A2:A5, Revenue!B:B, Revenue!2:3)", &at)
        .unwrap();
    f.doc.set_property(f.notes, "x", Slot::from(formula)).unwrap();
    // Inside: it grows. Whole columns don't change with rows.
    f.doc.shift_lines(f.revenue, Axis::Rows, rows(2, 1)).unwrap();
    assert_eq!(shown(&f, &at), "=TESTFN(Revenue!A2:A6, Revenue!B:B, Revenue!2:4)");
    // Before its first line: it moves.
    f.doc.shift_lines(f.revenue, Axis::Rows, rows(1, 1)).unwrap();
    assert_eq!(shown(&f, &at), "=TESTFN(Revenue!A3:A7, Revenue!B:B, Revenue!3:5)");
    // After its last line: nothing changes.
    f.doc.shift_lines(f.revenue, Axis::Rows, rows(7, 1)).unwrap();
    assert_eq!(shown(&f, &at), "=TESTFN(Revenue!A3:A7, Revenue!B:B, Revenue!3:5)");
    f.doc.shift_lines(f.revenue, Axis::Columns, rows(1, 2)).unwrap();
    assert_eq!(shown(&f, &at), "=TESTFN(Revenue!A3:A7, Revenue!D:D, Revenue!3:5)");
}

#[test]
fn r42_a_range_shrinks_when_some_of_its_lines_are_deleted() {
    let mut f = fixture();
    let at = f.property(f.notes, "x");
    let formula = f.compile("=TESTFN(Revenue!A2:A9)", &at).unwrap();
    f.doc.set_property(f.notes, "x", Slot::from(formula)).unwrap();
    // Rows 4 and 5 go: two lines out of the middle.
    f.doc.shift_lines(f.revenue, Axis::Rows, delete(3, 2)).unwrap();
    assert_eq!(shown(&f, &at), "=TESTFN(Revenue!A2:A7)");
    // Rows 1 to 3 go: the start is cut off.
    f.doc.shift_lines(f.revenue, Axis::Rows, delete(0, 3)).unwrap();
    assert_eq!(shown(&f, &at), "=TESTFN(Revenue!A1:A4)");
    // Rows 4 to 10 go: the end is cut off.
    f.doc.shift_lines(f.revenue, Axis::Rows, delete(3, 7)).unwrap();
    assert_eq!(shown(&f, &at), "=TESTFN(Revenue!A1:A3)");
    // Every line goes: `#REF!`.
    f.doc.shift_lines(f.revenue, Axis::Rows, delete(0, 3)).unwrap();
    assert_eq!(shown(&f, &at), "=TESTFN(#REF!)");
    let kept = f.doc.formula_at(&at).unwrap();
    assert!(kept.tree().references()[0].deleted);
}

#[test]
fn r42_a_reference_into_deleted_lines_is_kept_and_written_ref() {
    // The reference keeps its id and its deleted mark.
    let mut f = fixture();
    let at = f.property(f.notes, "x");
    let formula = f.compile("=Revenue!B3+1", &at).unwrap();
    f.doc.set_property(f.notes, "x", Slot::from(formula)).unwrap();
    f.doc.shift_lines(f.revenue, Axis::Rows, delete(2, 1)).unwrap();
    assert_eq!(shown(&f, &at), "=#REF!+1");
    let kept = f.doc.formula_at(&at).unwrap();
    let reference = kept.tree().references()[0].clone();
    assert!(reference.deleted);
    assert_eq!(reference.target, Target::Block(f.revenue));
    // Later inserts and deletes leave it alone.
    f.doc.shift_lines(f.revenue, Axis::Rows, rows(0, 5)).unwrap();
    assert_eq!(shown(&f, &at), "=#REF!+1");
}

#[test]
fn r42_an_insert_pushing_a_formula_reference_past_the_edge_answers_out_of_range() {
    // Nothing changes.
    let mut f = fixture();
    let at = f.property(f.notes, "x");
    let formula = f.compile("=Revenue!A1048576+Revenue!A1:A1048576", &at).unwrap();
    f.doc.set_property(f.notes, "x", Slot::from(formula)).unwrap();
    let before = f.doc.formula_at(&at).unwrap();
    assert_eq!(
        f.doc.shift_lines(f.revenue, Axis::Rows, rows(0, 1)).map(|_| ()),
        Err(EngineError::OutOfRange)
    );
    assert!(f.doc.formula_at(&at).unwrap().same_tree(&before));
}

#[test]
fn r42_a_plain_cell_moves_with_its_own_grid_only() {
    let mut f = fixture();
    let revenue = f.revenue;
    let at = put(&mut f, revenue, 0, 5, "=B3+$B$3");
    let other = block(&mut f.doc, "Other", Some(Grid::new().into()));
    f.doc.shift_lines(other, Axis::Rows, rows(0, 4)).unwrap();
    assert_eq!(shown(&f, &at), "=B3+$B$3");
    f.doc.shift_lines(f.revenue, Axis::Rows, rows(1, 4)).unwrap();
    assert_eq!(shown(&f, &at), "=B7+$B$7");
}

#[test]
fn r42_one_span_shift_moves_every_reference() {
    let insert = rows(3, 2);
    assert_eq!(insert.span(0, 1, 100), SpanShifted::To(0, 1));
    assert_eq!(insert.span(1, 5, 100), SpanShifted::To(1, 7));
    assert_eq!(insert.span(3, 5, 100), SpanShifted::To(5, 7));
    assert_eq!(insert.span(3, 3, 100), SpanShifted::To(5, 5));
    assert_eq!(insert.span(90, 98, 100), SpanShifted::PastEdge);
    let cut = delete(3, 2);
    assert_eq!(cut.span(1, 2, 100), SpanShifted::To(1, 2));
    assert_eq!(cut.span(1, 8, 100), SpanShifted::To(1, 6));
    assert_eq!(cut.span(3, 8, 100), SpanShifted::To(3, 6));
    assert_eq!(cut.span(1, 4, 100), SpanShifted::To(1, 2));
    assert_eq!(cut.span(3, 4, 100), SpanShifted::Deleted);
    assert_eq!(cut.span(4, 4, 100), SpanShifted::Deleted);
    assert_eq!(cut.span(6, 9, 100), SpanShifted::To(4, 7));
    // A single cell is a span of one line, so it moves as `position` says.
    for line in 0..10 {
        for shift in [insert, cut] {
            let one = match shift.position(line, 100) {
                Shifted::To(to) => SpanShifted::To(to, to),
                Shifted::Deleted => SpanShifted::Deleted,
                Shifted::PastEdge => SpanShifted::PastEdge,
            };
            assert_eq!(shift.span(line, line, 100), one);
        }
    }
}

// --- Broken references --------------------------------------------------

#[test]
fn r57_a_reference_to_a_removed_block_is_written_ref() {
    let mut f = fixture();
    let at = f.property(f.notes, "x");
    let formula = f.compile("=Revenue!B3+Rate", &at).unwrap();
    f.doc.remove_block(f.revenue).unwrap();
    f.doc.remove_named_item(f.rate).unwrap();
    assert_eq!(f.text(&formula, &at), "=#REF!+#REF!");
    // The tree still holds the ids.
    let references = formula.tree().references();
    assert_eq!(references[0].target, Target::Block(f.revenue));
    assert_eq!(references[1].target, Target::Name(f.rate));
}

#[test]
fn r41_a_block_with_no_name_answers_unnamed_block_for_the_text() {
    let mut f = fixture();
    let at = f.property(f.notes, "x");
    let formula = f.compile("=Chart1.chart_type", &at).unwrap();
    f.doc.remove_property(f.chart, "_name").unwrap();
    assert_eq!(
        f.doc.formula_text(&formula, &at, &f.functions),
        Err(EngineError::UnnamedBlock)
    );
}

// --- Named ranges (R50) --------------------------------------------------

#[test]
fn r50_a_named_item_can_hold_a_range() {
    let mut f = fixture();
    let data = f.doc.keys.intern(DATA);
    let grid = Address::block(f.revenue).then(Step::Key(data));
    let area = RangePart::Cells {
        rows: Extent::Lines(Coord::Absolute(1), Coord::Absolute(4)),
        columns: Extent::Whole,
    };
    let id = f.doc.add_named_range("Block2to5", grid.clone(), area).unwrap();
    // A range isn't one slot (R41); its values are read as a result.
    assert_eq!(
        f.doc.reach(&Address::name(id)).map(|_| ()).unwrap_err().kind(),
        EngineErrorKind::InvalidReference
    );
    // It shifts through the same span shift as formulas.
    f.doc.shift_lines(f.revenue, Axis::Rows, rows(2, 3)).unwrap();
    let range = match &f.doc.named_item(id).unwrap().content {
        Named::Reference(reference) => reference.range.clone().unwrap(),
        other => panic!("{other:?}"),
    };
    assert_eq!(
        range,
        RangePart::Cells {
            rows: Extent::Lines(Coord::Absolute(1), Coord::Absolute(7)),
            columns: Extent::Whole,
        }
    );
    f.doc.shift_lines(f.revenue, Axis::Rows, delete(0, 20)).unwrap();
    match &f.doc.named_item(id).unwrap().content {
        Named::Reference(reference) => assert!(reference.deleted),
        other => panic!("{other:?}"),
    }
    // Its positions are fixed: a relative part is refused.
    let relative = RangePart::Cells {
        rows: Extent::Lines(Coord::Relative(1), Coord::Absolute(4)),
        columns: Extent::Whole,
    };
    assert_eq!(
        f.doc.add_named_range("Loose", grid, relative).map(|_| ()),
        Err(EngineError::InvalidReference)
    );
    // A formula reads it by name.
    let at = f.property(f.notes, "x");
    assert_eq!(f.round_at("=TESTFN(Block2to5)", &at), "=TESTFN(Block2to5)");
}

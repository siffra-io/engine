//! R42, R62, R64, R70–R72, R90: grid slices, row and column inserts and
//! deletes, the references they shift, and the grid limits.

use std::collections::BTreeMap;

use super::PushRow;
use crate::document::DATA;
use crate::*;

use super::document_with_ids;

const LAST_ROW: u32 = 1_048_575;
const LAST_COLUMN: u32 = 16_383;

fn number(n: f64) -> Slot {
    Slot::new(Value::number(n))
}

fn number_of(slot: Option<&Slot>) -> Option<f64> {
    match slot?.value()? {
        Value::Literal(Literal::Number(n)) => Some(*n),
        _ => None,
    }
}

fn insert(at: u32, count: u32) -> LineShift {
    LineShift::Insert { at, count }
}

fn delete(at: u32, count: u32) -> LineShift {
    LineShift::Delete { at, count }
}

/// A document with one block `Revenue` whose data is the given Grid.
fn doc_with(grid: Grid) -> (Document, BlockId) {
    let mut doc = document_with_ids(4, 0);
    let id = doc.add_block();
    doc.set_block_name(id, "Revenue").unwrap();
    doc.set_property(id, DATA, Slot::new(grid.into())).unwrap();
    (doc, id)
}

/// The address of a cell of the block's Grid (R40).
fn cell(doc: &mut Document, block: BlockId, row: u32, column: u32) -> Address {
    let data = doc.keys.intern(DATA);
    Address::block(block)
        .then(Step::Key(data))
        .then(Step::Cell(row, column))
}

fn target(doc: &Document, id: NameId) -> Reference {
    match &doc.named_item(id).unwrap().content {
        Named::Reference(reference) => reference.clone(),
        Named::Value(_) => panic!("not a reference"),
    }
}

fn cell_of(reference: &Reference) -> (u32, u32) {
    match reference.target.path.last() {
        Some(Step::Cell(row, column)) => (*row, *column),
        other => panic!("not a cell: {other:?}"),
    }
}

// --- R70, R71: slices ----------------------------------------------------

#[test]
fn r70_a_slice_is_one_column_by_1024_rows() {
    assert_eq!(Shape::DEFAULT.height(), 1024);
    let mut grid = Grid::new();
    grid.set(0, 0, number(1.0)).unwrap();
    grid.set(1023, 0, number(2.0)).unwrap();
    assert_eq!(grid.slice_count(), 1);
    grid.set(1024, 0, number(3.0)).unwrap();
    assert_eq!(grid.slice_count(), 2);
    grid.set(0, 1, number(4.0)).unwrap();
    assert_eq!(grid.slice_count(), 3);
}

#[test]
fn r70_a_slice_exists_only_once_something_is_in_it() {
    let mut grid = Grid::new();
    assert_eq!(grid.slice_count(), 0);
    assert_eq!(grid.heap_bytes(), 0);
    grid.set(500_000, 9_000, number(1.0)).unwrap();
    assert_eq!(grid.slice_count(), 1);
    grid.set(500_000, 9_000, Slot::empty()).unwrap();
    assert_eq!(grid.slice_count(), 0);
    // A style-only cell is a real slot (R31), so its slice stays.
    grid.set(7, 7, Slot::empty().with_style(StyleId(1))).unwrap();
    assert_eq!(grid.slice_count(), 1);
}

#[test]
fn r71_a_slice_keeps_only_filled_cells_until_mostly_full() {
    let mut grid = Grid::new();
    for row in 0..10 {
        grid.set(row * 3, 0, number(f64::from(row))).unwrap();
    }
    let sparse = grid.heap_bytes();
    // Mostly full: past the threshold the slice keeps a seat for every row.
    for row in 0..900 {
        grid.set(row, 0, number(f64::from(row))).unwrap();
    }
    let dense = grid.heap_bytes();
    assert!(sparse < dense / 10, "sparse {sparse} vs dense {dense}");
    for row in 0..900 {
        assert_eq!(number_of(grid.get(row, 0)), Some(f64::from(row)));
    }
    // Emptied again, it keeps only its filled cells.
    for row in 10..900 {
        grid.set(row, 0, Slot::empty()).unwrap();
    }
    assert!(grid.heap_bytes() < dense / 10);
    assert_eq!(grid.len(), 10);
}

/// A small fixed random sequence, so the test is the same on every run.
fn steps(seed: u64) -> impl Iterator<Item = u64> {
    let mut state = seed;
    std::iter::repeat_with(move || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        state >> 33
    })
}

#[test]
fn r71_reads_and_writes_match_a_plain_map_at_every_density() {
    // Small slices and a low threshold, so slices switch both ways often.
    for percent in [10, 50, 90] {
        let mut grid = Grid::with_shape(Shape::new(64, percent).unwrap());
        let mut model = BTreeMap::new();
        let mut random = steps(u64::from(percent));
        for _ in 0..20_000 {
            let row = (random.next().unwrap() % 300) as u32;
            let column = (random.next().unwrap() % 3) as u32;
            if random.next().unwrap().is_multiple_of(3) {
                grid.set(row, column, Slot::empty()).unwrap();
                model.remove(&(column, row));
            } else {
                let n = random.next().unwrap() as f64;
                grid.set(row, column, number(n)).unwrap();
                model.insert((column, row), n);
            }
        }
        assert_eq!(grid.len(), model.len());
        let stored: Vec<((u32, u32), f64)> = grid
            .cells()
            .map(|((row, column), slot)| ((column, row), number_of(Some(slot)).unwrap()))
            .collect();
        let expected: Vec<((u32, u32), f64)> = model.iter().map(|(&at, &n)| (at, n)).collect();
        assert_eq!(stored, expected);
        let scanned: Vec<(u32, u32)> = grid.range(100..200, 1..3).map(|(at, _)| at).collect();
        let expected: Vec<(u32, u32)> = model
            .keys()
            .filter(|(column, row)| (100..200).contains(row) && (1..3).contains(column))
            .map(|&(column, row)| (row, column))
            .collect();
        assert_eq!(scanned, expected);
    }
}

#[test]
fn r70_a_range_scan_reads_only_its_rows_and_columns() {
    let mut grid = Grid::new();
    for (row, column) in [(0, 0), (1023, 1), (1024, 1), (5000, 1), (2000, 2), (2000, 3)] {
        grid.set(row, column, number(1.0)).unwrap();
    }
    let found: Vec<(u32, u32)> = grid.range(1000..2001, 1..3).map(|(at, _)| at).collect();
    assert_eq!(found, vec![(1023, 1), (1024, 1), (2000, 2)]);
    assert_eq!(grid.range(5..5, 0..4).count(), 0);
    assert_eq!(grid.range(0..LAST_ROW + 1, 0..LAST_COLUMN + 1).count(), 6);
}

#[test]
fn r70_a_range_looks_up_only_the_slices_it_covers() {
    let mut grid = Grid::new();
    // Columns with slices before, inside and after the rows asked for, and
    // columns before and after the columns asked for.
    for column in [0, 2, 3, 5, 8, 9] {
        for row in [10, 1500, 3000, 9000] {
            grid.set(row, column, number(f64::from(row))).unwrap();
        }
    }
    let found: Vec<(u32, u32)> = grid.range(1024..3100, 2..9).map(|(at, _)| at).collect();
    let expected: Vec<(u32, u32)> = [2, 3, 5, 8]
        .into_iter()
        .flat_map(|column| [(1500, column), (3000, column)])
        .collect();
    assert_eq!(found, expected);
    // A column with no slice in the rows is skipped.
    grid.set(0, 4, number(1.0)).unwrap();
    assert_eq!(grid.range(1024..3100, 4..5).count(), 0);
    assert_eq!(grid.range(0..1, 0..LAST_COLUMN + 1).count(), 1);
}

#[test]
fn r71_the_depth_follows_cells_without_visiting_them() {
    let mut grid = Grid::new();
    let list = || Slot::new(List::from_slots([number(1.0)]).unwrap().into());
    grid.set(3, 3, list()).unwrap();
    assert_eq!(grid.depth(), 2);
    grid.set(3, 3, number(1.0)).unwrap();
    assert_eq!(grid.depth(), 1);
}

// --- R90: the limits -------------------------------------------------------

#[test]
fn r90_reads_and_writes_at_the_last_row_and_column() {
    let mut grid = Grid::new();
    grid.set(LAST_ROW, LAST_COLUMN, number(9.0)).unwrap();
    assert_eq!(number_of(grid.get(LAST_ROW, LAST_COLUMN)), Some(9.0));
    assert_eq!(
        grid.range(LAST_ROW..LAST_ROW + 1, LAST_COLUMN..LAST_COLUMN + 1).count(),
        1
    );
    assert_eq!(
        grid.set(LAST_ROW + 1, 0, number(1.0)).map(|_| ()),
        Err(EngineError::OutOfRange)
    );
    assert_eq!(
        grid.set(0, LAST_COLUMN + 1, number(1.0)).map(|_| ()),
        Err(EngineError::OutOfRange)
    );
    assert!(grid.get(LAST_ROW + 1, 0).is_none());
}

#[test]
fn r90_an_insert_that_pushes_a_cell_past_the_edge_is_out_of_range_and_changes_nothing() {
    let mut grid = Grid::new();
    grid.set(LAST_ROW, 4, number(1.0)).unwrap();
    grid.set(0, 4, number(2.0)).unwrap();
    let (mut doc, id) = doc_with(grid);
    let refused = doc.shift_lines(id, Axis::Rows, insert(0, 1));
    assert_eq!(refused.map(|_| ()), Err(EngineError::OutOfRange));
    let grid = doc.grid(id).unwrap();
    assert_eq!(number_of(grid.get(LAST_ROW, 4)), Some(1.0));
    assert_eq!(number_of(grid.get(0, 4)), Some(2.0));

    let mut grid = Grid::new();
    grid.set(10, LAST_COLUMN, number(1.0)).unwrap();
    let (mut doc, id) = doc_with(grid);
    let refused = doc.shift_lines(id, Axis::Columns, insert(LAST_COLUMN, 1));
    assert_eq!(refused.map(|_| ()), Err(EngineError::OutOfRange));
    assert_eq!(number_of(doc.grid(id).unwrap().get(10, LAST_COLUMN)), Some(1.0));
}

#[test]
fn r90_an_insert_that_pushes_a_style_size_or_reference_past_the_edge_is_out_of_range() {
    let mut styled = Grid::new();
    styled.set_row_style(LAST_ROW, Some(StyleId(1))).unwrap();
    let mut sized = Grid::new();
    sized.set_column_size(LAST_COLUMN, Some(30)).unwrap();
    for (grid, axis) in [(styled, Axis::Rows), (sized, Axis::Columns)] {
        let (mut doc, id) = doc_with(grid);
        assert_eq!(
            doc.shift_lines(id, axis, insert(0, 1)).map(|_| ()),
            Err(EngineError::OutOfRange)
        );
    }

    let (mut doc, id) = doc_with(Grid::new());
    let edge = cell(&mut doc, id, LAST_ROW, 0);
    let name = doc.add_named_reference("Edge", edge.clone()).unwrap();
    let refused = doc.shift_lines(id, Axis::Rows, insert(LAST_ROW, 1));
    assert_eq!(refused.map(|_| ()), Err(EngineError::OutOfRange));
    assert_eq!(target(&doc, name).target, edge);
}

#[test]
fn r90_an_insert_whose_pushed_off_tail_is_empty_is_carried_out() {
    let mut grid = Grid::new();
    grid.set(LAST_ROW - 1, 0, number(1.0)).unwrap();
    let (mut doc, id) = doc_with(grid);
    doc.shift_lines(id, Axis::Rows, insert(0, 1)).unwrap();
    assert_eq!(number_of(doc.grid(id).unwrap().get(LAST_ROW, 0)), Some(1.0));
    // One more row would push it off.
    assert_eq!(
        doc.shift_lines(id, Axis::Rows, insert(0, 1)).map(|_| ()),
        Err(EngineError::OutOfRange)
    );
}

#[test]
fn r90_lines_inserted_or_deleted_must_lie_inside_the_grid() {
    let (mut doc, id) = doc_with(Grid::new());
    for (axis, shift) in [
        (Axis::Rows, insert(LAST_ROW + 1, 1)),
        (Axis::Rows, insert(LAST_ROW, 2)),
        (Axis::Rows, delete(LAST_ROW, 2)),
        (Axis::Columns, insert(LAST_COLUMN + 1, 1)),
        (Axis::Columns, delete(0, LAST_COLUMN + 2)),
        (Axis::Rows, insert(5, u32::MAX)),
    ] {
        assert_eq!(
            doc.shift_lines(id, axis, shift).map(|_| ()),
            Err(EngineError::OutOfRange),
            "{axis:?} {shift:?}"
        );
    }
    // The last row and column themselves can be inserted and deleted.
    doc.shift_lines(id, Axis::Rows, insert(LAST_ROW, 1)).unwrap();
    doc.shift_lines(id, Axis::Columns, delete(LAST_COLUMN, 1)).unwrap();
    doc.shift_lines(id, Axis::Rows, delete(0, LAST_ROW + 1)).unwrap();
}

#[test]
fn r90_deleting_at_the_edge_hands_back_the_last_row() {
    let mut grid = Grid::new();
    grid.set(LAST_ROW, LAST_COLUMN, number(3.0)).unwrap();
    let (mut doc, id) = doc_with(grid);
    let removed = doc.shift_lines(id, Axis::Rows, delete(LAST_ROW, 1)).unwrap();
    assert_eq!(removed.cells.len(), 1);
    assert_eq!(removed.cells[0].0, (LAST_ROW, LAST_COLUMN));
    assert!(doc.grid(id).unwrap().is_empty());
}

// --- R42: inserts and deletes shift cells and references -------------------

#[test]
fn r42_inserting_rows_shifts_the_cells_after_them() {
    let mut grid = Grid::new();
    for row in [0, 4, 5, 1023, 1024, 3000] {
        grid.set(row, 2, number(f64::from(row))).unwrap();
    }
    let (mut doc, id) = doc_with(grid);
    doc.shift_lines(id, Axis::Rows, insert(5, 3)).unwrap();
    let grid = doc.grid(id).unwrap();
    for (row, value) in [(0, 0), (4, 4), (8, 5), (1026, 1023), (1027, 1024), (3003, 3000)] {
        assert_eq!(number_of(grid.get(row, 2)), Some(f64::from(value)), "row {row}");
    }
    assert!(grid.get(5, 2).is_none());
    assert_eq!(grid.len(), 6);
}

#[test]
fn r42_deleting_rows_shifts_the_cells_after_them_and_hands_back_the_deleted() {
    let mut grid = Grid::new();
    for row in [0, 4, 5, 6, 2000] {
        grid.set(row, 1, number(f64::from(row))).unwrap();
    }
    let (mut doc, id) = doc_with(grid);
    let removed = doc.shift_lines(id, Axis::Rows, delete(4, 2)).unwrap();
    let removed: Vec<(u32, u32)> = removed.cells.iter().map(|(at, _)| *at).collect();
    assert_eq!(removed, vec![(4, 1), (5, 1)]);
    let grid = doc.grid(id).unwrap();
    assert_eq!(number_of(grid.get(4, 1)), Some(6.0));
    assert_eq!(number_of(grid.get(1998, 1)), Some(2000.0));
    assert_eq!(grid.len(), 3);
}

#[test]
fn r42_inserting_and_deleting_columns_moves_whole_slices() {
    let mut grid = Grid::new();
    for column in [0, 1, 2, 9] {
        grid.set(7, column, number(f64::from(column))).unwrap();
    }
    let (mut doc, id) = doc_with(grid);
    doc.shift_lines(id, Axis::Columns, insert(1, 2)).unwrap();
    let grid = doc.grid(id).unwrap();
    let columns: Vec<u32> = grid.cells().map(|((_, column), _)| column).collect();
    assert_eq!(columns, vec![0, 3, 4, 11]);
    let removed = doc.shift_lines(id, Axis::Columns, delete(3, 1)).unwrap();
    assert_eq!(removed.cells.len(), 1);
    let grid = doc.grid(id).unwrap();
    assert_eq!(number_of(grid.get(7, 3)), Some(2.0));
    assert_eq!(number_of(grid.get(7, 10)), Some(9.0));
}

#[test]
fn r42_a_column_insert_moves_slices_without_touching_their_cells() {
    // A slice filled past the threshold and then emptied to just above the
    // way back (R71) stays dense. Putting its cells back one by one would make
    // a sparse slice; moving the whole slice keeps it dense.
    let mut grid = Grid::new();
    for row in 0..600 {
        grid.set(row, 2, number(f64::from(row))).unwrap();
    }
    for row in 300..600 {
        grid.set(row, 2, Slot::empty()).unwrap();
    }
    assert!(grid.is_dense(0, 2));
    let (mut doc, id) = doc_with(grid);
    doc.shift_lines(id, Axis::Columns, insert(0, 5)).unwrap();
    let grid = doc.grid(id).unwrap();
    assert!(grid.is_dense(0, 7), "the slice was rebuilt instead of moved");
    assert_eq!(number_of(grid.get(299, 7)), Some(299.0));
    assert_eq!(grid.len(), 300);
    doc.shift_lines(id, Axis::Columns, delete(1, 3)).unwrap();
    assert!(doc.grid(id).unwrap().is_dense(0, 4));
}

#[test]
fn r42_the_edge_check_finds_the_last_row_of_every_column() {
    // The last row sits in an early column, behind later columns whose last
    // cells are higher up.
    let mut grid = Grid::new();
    grid.set(LAST_ROW, 1, number(1.0)).unwrap();
    grid.set(5, 1, number(2.0)).unwrap();
    for column in [0, 3, 900] {
        grid.set(7, column, number(3.0)).unwrap();
        grid.set(2048, column, number(4.0)).unwrap();
    }
    let (mut doc, id) = doc_with(grid);
    assert_eq!(
        doc.shift_lines(id, Axis::Rows, insert(10, 1)).map(|_| ()),
        Err(EngineError::OutOfRange)
    );
    // Below the last filled row of every column, the insert goes ahead.
    let mut grid = Grid::new();
    for column in [0, 3, 900] {
        grid.set(2048, column, number(4.0)).unwrap();
    }
    let (mut doc, id) = doc_with(grid);
    doc.shift_lines(id, Axis::Rows, insert(0, LAST_ROW - 2048)).unwrap();
    assert_eq!(number_of(doc.grid(id).unwrap().get(LAST_ROW, 900)), Some(4.0));
}

#[test]
fn r42_an_insert_shifts_named_references_into_the_grid() {
    let (mut doc, id) = doc_with(Grid::new());
    let after = cell(&mut doc, id, 10, 3);
    let before = cell(&mut doc, id, 2, 3);
    let after = doc.add_named_reference("After", after).unwrap();
    let before = doc.add_named_reference("Before", before).unwrap();
    doc.shift_lines(id, Axis::Rows, insert(5, 4)).unwrap();
    assert_eq!(cell_of(&target(&doc, after)), (14, 3));
    assert_eq!(cell_of(&target(&doc, before)), (2, 3));
    doc.shift_lines(id, Axis::Columns, insert(0, 1)).unwrap();
    assert_eq!(cell_of(&target(&doc, after)), (14, 4));
    assert_eq!(cell_of(&target(&doc, before)), (2, 4));
}

#[test]
fn r42_a_shifted_reference_reads_the_same_cell() {
    let mut grid = Grid::new();
    grid.set(10, 3, number(42.0)).unwrap();
    let (mut doc, id) = doc_with(grid);
    let at = cell(&mut doc, id, 10, 3);
    let name = doc.add_named_reference("Answer", at).unwrap();
    doc.shift_lines(id, Axis::Rows, delete(0, 4)).unwrap();
    doc.shift_lines(id, Axis::Columns, insert(2, 1)).unwrap();
    let Reached::Slot(slot) = doc.reach(&Address::name(name)).unwrap() else {
        panic!("not a slot");
    };
    assert_eq!(number_of(Some(slot)), Some(42.0));
}

#[test]
fn r42_a_reference_into_deleted_rows_is_kept_and_reads_deleted_reference() {
    let mut grid = Grid::new();
    grid.set(5, 0, number(1.0)).unwrap();
    grid.set(9, 0, number(2.0)).unwrap();
    let (mut doc, id) = doc_with(grid);
    let at = cell(&mut doc, id, 5, 0);
    let name = doc.add_named_reference("Gone", at.clone()).unwrap();
    doc.shift_lines(id, Axis::Rows, delete(4, 3)).unwrap();
    let kept = target(&doc, name);
    assert_eq!(kept.target, at);
    assert!(kept.deleted);
    // Row 5 now holds what was row 9, but the reference doesn't read it.
    assert_eq!(
        doc.reach(&Address::name(name)).map(|_| ()),
        Err(EngineError::DeletedReference)
    );
    // A later insert doesn't bring it back.
    doc.shift_lines(id, Axis::Rows, insert(0, 3)).unwrap();
    assert_eq!(target(&doc, name), kept);
    assert_eq!(EngineError::DeletedReference.kind().model_name(), "deleted_reference");
}

#[test]
fn r42_a_reference_through_a_name_for_the_whole_grid_shifts() {
    let (mut doc, id) = doc_with(Grid::new());
    let data = doc.keys.intern(DATA);
    let whole = doc
        .add_named_reference("Sheet", Address::block(id).then(Step::Key(data)))
        .unwrap();
    let through = doc
        .add_named_reference("Through", Address::name(whole).then(Step::Cell(6, 1)))
        .unwrap();
    doc.shift_lines(id, Axis::Rows, insert(0, 2)).unwrap();
    assert_eq!(target(&doc, through).target.path, vec![Step::Cell(8, 1)]);
    assert_eq!(target(&doc, whole).target.path, vec![Step::Key(data)]);
}

#[test]
fn r42_a_name_for_a_cell_shifts_once_and_names_through_it_follow() {
    let (mut doc, id) = doc_with(Grid::new());
    let at = cell(&mut doc, id, 6, 1);
    let first = doc.add_named_reference("First", at).unwrap();
    let second = doc.add_named_reference("Second", Address::name(first)).unwrap();
    doc.shift_lines(id, Axis::Rows, insert(0, 2)).unwrap();
    assert_eq!(cell_of(&target(&doc, first)), (8, 1));
    assert_eq!(target(&doc, second).target, Address::name(first));
}

#[test]
fn r42_references_into_other_blocks_and_tables_dont_shift() {
    let (mut doc, id) = doc_with(Grid::new());
    let other = doc.add_block();
    let mut grid = Grid::new();
    grid.set(9, 0, number(1.0)).unwrap();
    doc.set_property(other, DATA, Slot::new(grid.into())).unwrap();
    let elsewhere = cell(&mut doc, other, 9, 0);
    let name = doc.add_named_reference("Elsewhere", elsewhere.clone()).unwrap();
    doc.shift_lines(id, Axis::Rows, insert(0, 5)).unwrap();
    assert_eq!(target(&doc, name).target, elsewhere);
}

#[test]
fn r42_the_shift_function_moves_one_position() {
    let limit = 100;
    assert_eq!(insert(5, 2).position(4, limit), Shifted::To(4));
    assert_eq!(insert(5, 2).position(5, limit), Shifted::To(7));
    assert_eq!(insert(5, 2).position(98, limit), Shifted::PastEdge);
    assert_eq!(delete(5, 2).position(5, limit), Shifted::Deleted);
    assert_eq!(delete(5, 2).position(6, limit), Shifted::Deleted);
    assert_eq!(delete(5, 2).position(7, limit), Shifted::To(5));
    assert_eq!(delete(5, 2).position(4, limit), Shifted::To(4));
}

#[test]
fn r42_only_a_grid_has_rows_to_insert() {
    let mut doc = Document::new();
    let empty = doc.add_block();
    assert_eq!(
        doc.shift_lines(empty, Axis::Rows, insert(0, 1)).map(|_| ()),
        Err(EngineError::MissingProperty)
    );
    let listed = doc.add_block();
    let list = List::from_slots([number(1.0)]).unwrap();
    doc.set_property(listed, DATA, Slot::new(list.into())).unwrap();
    assert_eq!(
        doc.shift_lines(listed, Axis::Rows, insert(0, 1)).map(|_| ()),
        Err(EngineError::InvalidReference)
    );
    assert_eq!(
        doc.shift_lines(BlockId(99), Axis::Rows, insert(0, 1)).map(|_| ()),
        Err(EngineError::MissingBlock)
    );
}

#[test]
fn r72_grids_cant_be_sorted() {
    // R72 is an absence: a Grid has no sort, only Tables do (R73). Sorting a
    // grid's data means putting it in a Table.
    let mut table = Table::new(&["n"]).unwrap();
    let mut grid = Grid::new();
    for (row, n) in [3.0, 1.0, 2.0].into_iter().enumerate() {
        grid.set(row as u32, 0, number(n)).unwrap();
    }
    for ((_, _), slot) in grid.cells() {
        table.push_row(vec![slot.clone()]).unwrap();
    }
    table.sort_rows(table.field_id("n").unwrap(), false, &[]).unwrap();
    let field = table.field_id("n").unwrap();
    let sorted: Vec<f64> = (0..3).map(|row| number_of(table.get(row, field)).unwrap()).collect();
    assert_eq!(sorted, vec![1.0, 2.0, 3.0]);
    assert_eq!(number_of(grid.get(0, 0)), Some(3.0));
}

// --- R62, R64: row and column styles and sizes -----------------------------

#[test]
fn r62_a_grid_holds_row_and_column_styles() {
    let mut grid = Grid::new();
    grid.set_row_style(3, Some(StyleId(1))).unwrap();
    grid.set_column_style(LAST_COLUMN, Some(StyleId(2))).unwrap();
    assert_eq!(grid.row_style(3), Some(StyleId(1)));
    assert_eq!(grid.column_style(LAST_COLUMN), Some(StyleId(2)));
    assert_eq!(grid.row_style(4), None);
    assert_eq!(grid.set_row_style(3, None).unwrap(), Some(StyleId(1)));
    assert_eq!(
        grid.set_row_style(LAST_ROW + 1, Some(StyleId(1))),
        Err(EngineError::OutOfRange)
    );
    // Only the ids are stored; the cascade comes in step 4 (R63).
    assert!(grid.is_empty());
}

#[test]
fn r64_a_grid_holds_sizes_in_4px_units() {
    let mut grid = Grid::new();
    // 32 px is 8 units, 112 px is 28.
    grid.set_row_size(0, Some(8)).unwrap();
    grid.set_column_size(0, Some(28)).unwrap();
    assert_eq!(grid.row_size(0), Some(8));
    assert_eq!(grid.column_size(0), Some(28));
    assert_eq!(grid.row_size(1), None);
    assert_eq!(
        grid.set_column_size(LAST_COLUMN + 1, Some(1)),
        Err(EngineError::OutOfRange)
    );
}

#[test]
fn r62_styles_and_sizes_move_with_their_lines_and_inserted_lines_start_blank() {
    let mut grid = Grid::new();
    grid.set_row_style(4, Some(StyleId(1))).unwrap();
    grid.set_row_size(4, Some(10)).unwrap();
    grid.set_row_style(8, Some(StyleId(2))).unwrap();
    grid.set_column_style(4, Some(StyleId(3))).unwrap();
    let (mut doc, id) = doc_with(grid);
    doc.shift_lines(id, Axis::Rows, insert(4, 2)).unwrap();
    let grid = doc.grid(id).unwrap();
    // Inserted rows 4 and 5 start with no style and no size.
    assert_eq!((grid.row_style(4), grid.row_size(4)), (None, None));
    assert_eq!((grid.row_style(5), grid.row_size(5)), (None, None));
    assert_eq!((grid.row_style(6), grid.row_size(6)), (Some(StyleId(1)), Some(10)));
    assert_eq!(grid.row_style(10), Some(StyleId(2)));
    // A row insert doesn't move column styles.
    assert_eq!(grid.column_style(4), Some(StyleId(3)));
    let removed = doc.shift_lines(id, Axis::Rows, delete(6, 1)).unwrap();
    assert_eq!(removed.styles, vec![(6, StyleId(1))]);
    assert_eq!(removed.sizes, vec![(6, 10)]);
    assert_eq!(doc.grid(id).unwrap().row_style(9), Some(StyleId(2)));
}

#[test]
fn r62_an_array_holds_row_and_column_styles() {
    let mut array = Array::new(2, 3).unwrap();
    array.set_row_style(1, Some(StyleId(4))).unwrap();
    array.set_column_style(2, Some(StyleId(5))).unwrap();
    assert_eq!(array.row_style(1), Some(StyleId(4)));
    assert_eq!(array.column_style(2), Some(StyleId(5)));
    assert_eq!(array.row_style(0), None);
    assert_eq!(array.set_row_style(2, Some(StyleId(1))), Err(EngineError::OutOfRange));
    assert_eq!(
        array.set_column_style(3, Some(StyleId(1))),
        Err(EngineError::OutOfRange)
    );
    assert_eq!(array.filled(), 0);
}

// --- Rulings before step 4 --------------------------

#[test]
fn r42_an_insert_whose_own_lines_reach_past_the_edge_is_out_of_range() {
    // Nothing is stored, so nothing is pushed off; the new lines alone don't fit.
    let (mut doc, id) = doc_with(Grid::new());
    for (axis, at) in [(Axis::Rows, LAST_ROW), (Axis::Columns, LAST_COLUMN)] {
        assert_eq!(
            doc.shift_lines(id, axis, insert(at, 2)).map(|_| ()),
            Err(EngineError::OutOfRange)
        );
    }
}

#[test]
fn r219_a_size_is_a_whole_number_of_steps_from_0_to_255() {
    let mut grid = Grid::new();
    for units in [0, 1, 7, 255] {
        grid.set_row_size(0, Some(units)).unwrap();
        assert_eq!(grid.row_size(0), Some(units));
    }
    for units in [256, u32::MAX] {
        assert_eq!(grid.set_row_size(0, Some(units)), Err(EngineError::OutOfRange));
        assert_eq!(grid.set_column_size(0, Some(units)), Err(EngineError::OutOfRange));
    }
    assert_eq!(grid.row_size(0), Some(255));
}

#[test]
fn r71_a_slice_goes_back_to_sparse_at_half_the_threshold() {
    // The default threshold is half of 1,024 rows: dense above 512 filled
    // cells, sparse again below 256.
    let mut grid = Grid::new();
    for row in 0..513 {
        grid.set(row, 0, number(1.0)).unwrap();
    }
    assert!(grid.is_dense(0, 0));
    for row in 256..513 {
        grid.set(row, 0, Slot::empty()).unwrap();
    }
    assert!(grid.is_dense(0, 0), "256 filled cells stay dense");
    grid.set(255, 0, Slot::empty()).unwrap();
    assert!(!grid.is_dense(0, 0), "below 256 the slice is sparse again");
}

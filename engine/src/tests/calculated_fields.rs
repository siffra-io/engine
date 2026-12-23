//! R239: calculated fields. A Table field holds a formula, and every cell
//! under it has that formula. One or more tests for each sentence of the
//! rule and for each place that rewrites a formula. Every case goes through
//! the byte API.

use super::copy_block::{layout, refused, same_as_fresh, text};
use super::fingerprint::fingerprint;
use super::wire::{Page, formula_text};
use crate::file::container::{Chunk, frame, write};
use crate::file::{KeptFile, open, save};
use crate::*;

const ITEM: FieldId = FieldId(0);
const QTY: FieldId = FieldId(1);
const TOTAL: FieldId = FieldId(2);
const NOTE: FieldId = FieldId(3);

const FORMULA: &str = "=[@Qty]*Rates!A1";

/// Orders (Item, Qty, Total, Note) with Qty 5, 3 and 1, Rates with A1 = 2
/// and B2 = 10, and Summary, whose A1 adds up Total.
pub(super) struct Example {
    pub(super) page: Page,
    table: Address,
    orders: BlockId,
    rates: BlockId,
    summary: BlockId,
}

/// The example with a plain Total.
fn plain(rows: usize) -> Example {
    let mut page = Page::new();
    let rates = page.grid("Rates", &[(0, 0, "2"), (1, 1, "10")]);
    let orders = page.grid("Orders", &[]);
    let table = Address::block(orders).then(Step::Key(page.data));
    let mut e = Example {
        page,
        table,
        orders,
        rates,
        summary: BlockId(0),
    };
    let set = e.replace(orders_table(rows));
    e.page.apply(vec![set]);
    e.summary = e.page.grid("Summary", &[(0, 0, "=TESTSUM(Orders[Total])")]);
    e
}

/// The example with Total calculated.
pub(super) fn calculated() -> Example {
    let mut e = plain(3);
    e.formula(Some(FORMULA));
    e
}

fn orders_table(rows: usize) -> Table {
    let mut table = Table::new(&["Item", "Qty", "Total", "Note"]).unwrap();
    for (at, (item, qty)) in [("Pen", 5.0), ("Pad", 3.0), ("Ink", 1.0)]
        .into_iter()
        .take(rows)
        .enumerate()
    {
        table.insert_row(at, row(item, qty)).unwrap();
    }
    table
}

fn row(item: &str, qty: f64) -> Vec<Slot> {
    vec![
        Slot::new(Value::text(item)),
        Slot::new(Value::number(qty)),
        Slot::empty(),
        Slot::empty(),
    ]
}

fn look() -> LookParts {
    let mut fill = Object::new();
    fill.set("n", Slot::new(Value::number(1.0))).unwrap();
    LookParts {
        fill: Some(fill),
        ..LookParts::default()
    }
}

impl Example {
    fn cell(&self, field: FieldId, row: u32) -> Address {
        self.table.clone().then(Step::Field(field, row))
    }

    fn replace(&self, table: Table) -> Operation {
        Operation::SetProperty {
            at: self.table.clone(),
            slot: Slot::new(table.into()),
        }
    }

    fn set_formula(&self, field: FieldId, text: Option<&str>) -> Operation {
        Operation::SetFieldFormula {
            table: self.table.clone(),
            field,
            text: text.map(String::from),
        }
    }

    /// Sets, changes or removes Total's formula.
    fn formula(&mut self, text: Option<&str>) -> Changes {
        let set = self.set_formula(TOTAL, text);
        self.page.apply(vec![set])
    }

    fn insert(&self, at: usize, rows: Vec<Vec<Slot>>) -> Operation {
        Operation::InsertRows {
            table: self.table.clone(),
            at,
            rows,
        }
    }

    /// Adds a row with this Qty at the end.
    fn add(&mut self, qty: f64) -> Changes {
        let insert = self.insert(self.now().row_count(), vec![row("New", qty)]);
        self.page.apply(vec![insert])
    }

    fn print(&mut self) -> String {
        fingerprint(self.page.engine.document_mut())
    }

    fn now(&self) -> Table {
        table_at(&self.page, &self.table)
    }

    /// What each cell of a field shows.
    fn shown(&self, field: FieldId) -> Vec<String> {
        shown(&self.page, &self.table, field)
    }

    fn totals(&self) -> Vec<String> {
        self.shown(TOTAL)
    }

    fn sum(&self) -> String {
        result(&self.page, &self.page.cell(self.summary, 0, 0))
    }

    /// The text of each formula under a field, and the field's own.
    fn texts(&mut self, field: FieldId) -> Vec<String> {
        let rows = self.now().row_count() as u32;
        let mut texts = vec![field_text(&self.page, &self.table, field)];
        texts.extend((0..rows).map(|row| {
            let at = self.cell(field, row);
            text(&mut self.page, &at)
        }));
        texts
    }

    /// Every formula of Total reads this.
    fn reads(&mut self, want: &str) {
        for text in self.texts(TOTAL) {
            assert_eq!(text, want);
        }
        same_as_fresh(&mut self.page);
    }

    fn undo(&mut self, changes: &Changes) {
        let reply = self.page.send(Request::Undo(changes.record.clone()));
        assert!(matches!(reply, Reply::Undo(Ok(_))), "{reply:?}");
    }

    fn redo(&mut self, changes: &Changes) {
        let reply = self.page.send(Request::Redo(changes.record.clone()));
        assert!(matches!(reply, Reply::Redo(Ok(_))), "{reply:?}");
    }

    /// Applies one transaction, then checks that its undo gives back the
    /// document before it, and its redo the one after.
    fn one_step(&mut self, operations: Vec<Operation>) -> Changes {
        let before = self.print();
        let changes = self.page.apply(operations);
        let after = self.print();
        self.undo(&changes);
        assert_eq!(self.print(), before);
        self.redo(&changes);
        assert_eq!(self.print(), after);
        changes
    }

    /// Every one of these is refused with `calculated_field`, and changes
    /// nothing.
    fn all_refused(&mut self, operations: Vec<Operation>) {
        let before = self.print();
        for operation in operations {
            let shown = format!("{operation:?}");
            assert_eq!(
                refused(&mut self.page, vec![operation]),
                EngineError::CalculatedField,
                "{shown}"
            );
        }
        assert_eq!(self.print(), before);
    }
}

fn table_at(page: &Page, at: &Address) -> Table {
    match page.engine.document().peek(at).unwrap().value() {
        Some(Value::Table(table)) => (**table).clone(),
        other => panic!("{other:?}"),
    }
}

fn result(page: &Page, at: &Address) -> String {
    match page.engine.document().result(at).unwrap().value {
        Value::Literal(Literal::Number(n)) => n.to_string(),
        Value::Literal(Literal::Text(text)) => text.to_string(),
        Value::Error(error) => error.kind.model_name().to_string(),
        Value::Empty => String::new(),
        other => format!("{other:?}"),
    }
}

fn shown(page: &Page, table: &Address, field: FieldId) -> Vec<String> {
    (0..table_at(page, table).row_count() as u32)
        .map(|row| result(page, &table.clone().then(Step::Field(field, row))))
        .collect()
}

/// A calculated field's formula as the outline answers it.
fn outlined(page: &mut Page, block: BlockId) -> Vec<(FieldId, String)> {
    match page.ask(Asked::Outline) {
        Ok(Answer::Outline(outline)) => {
            let block = outline.blocks.into_iter().find(|known| known.id == block).unwrap();
            block
                .field_formulas
                .into_iter()
                .map(|(id, text)| (id, text.to_string()))
                .collect()
        }
        other => panic!("{other:?}"),
    }
}

/// The formula a field keeps, as text.
fn field_text(page: &Page, table: &Address, field: FieldId) -> String {
    let doc = page.engine.document();
    match table_at(page, table).field_formula(field) {
        Some(Input::Formula(formula)) => doc
            .formula_text(
                formula,
                &table.clone().then(Step::Field(field, 0)),
                &super::recalc::functions(),
            )
            .unwrap(),
        other => format!("{other:?}"),
    }
}

// --- "it holds a formula, kept by field id, and every cell under it has that
// formula" ---

#[test]
fn r239_every_cell_under_a_calculated_field_has_its_formula() {
    let mut e = plain(3);
    assert_eq!(e.totals(), ["", "", ""]);
    e.formula(Some(FORMULA));
    assert_eq!(e.totals(), ["10", "6", "2"]);
    assert_eq!(e.sum(), "18");
    e.reads("=[@Qty]*Rates!A1");
    let orders = e.orders;
    assert_eq!(outlined(&mut e.page, orders), [(TOTAL, "=[@Qty]*Rates!A1".to_string())]);
}

#[test]
fn r239_the_formula_is_kept_by_field_id_through_a_rename_and_a_move() {
    let mut e = calculated();
    let table = e.table.clone();
    e.one_step(vec![
        Operation::RenameField {
            table: table.clone(),
            field: TOTAL,
            name: "Sum".into(),
        },
        Operation::MoveField {
            table: table.clone(),
            field: TOTAL,
            to: 0,
        },
        Operation::InsertField {
            table,
            at: 0,
            name: "First".into(),
        },
    ]);
    let mut cells = vec![Slot::empty(); 5];
    cells[3] = Slot::new(Value::number(4.0));
    let insert = e.insert(3, vec![cells]);
    e.page.apply(vec![insert]);
    assert_eq!(e.totals(), ["10", "6", "2", "8"]);
    e.reads("=[@Qty]*Rates!A1");
    assert_eq!(e.shown(ITEM), ["Pen", "Pad", "Ink", ""]);
}

// --- "`set_field_formula` sets, changes or removes it. Setting it replaces
// what the cells held; removing it leaves them Empty; each is one undo step."

#[test]
fn r239_setting_a_formula_replaces_values_and_formulas_and_keeps_looks_in_one_undo_step() {
    let mut e = plain(3);
    let (first, second, third) = (e.cell(TOTAL, 0), e.cell(TOTAL, 1), e.cell(TOTAL, 2));
    e.page.apply(vec![
        Operation::SetValue {
            at: first.clone(),
            value: Value::number(99.0),
        },
        Operation::SetFormula {
            at: second,
            text: "=Rates!B2+1".into(),
        },
        Operation::SetValue {
            at: third,
            value: List::from_slots([Slot::new(Value::number(4.0))]).unwrap().into(),
        },
        Operation::AddStyle { look: look() },
        Operation::SetStyle {
            at: first,
            style: Some(StyleId::made_by(3)),
        },
    ]);
    let set = e.set_formula(TOTAL, Some(FORMULA));
    let changes = e.one_step(vec![set]);
    assert_eq!(e.totals(), ["10", "6", "2"]);
    assert_eq!(e.now().get(0, TOTAL).unwrap().style, Some(StyleId(1)));
    e.undo(&changes);
    assert_eq!(e.totals()[..2], ["99", "11"]);
}

#[test]
fn r239_changing_a_formula_is_one_undo_step() {
    let mut e = calculated();
    let change = e.set_formula(TOTAL, Some("=[@Qty]+Rates!$B$2"));
    let changes = e.one_step(vec![change]);
    assert_eq!(e.totals(), ["15", "13", "11"]);
    e.reads("=[@Qty]+Rates!$B$2");
    e.undo(&changes);
    e.reads("=[@Qty]*Rates!A1");
    assert_eq!(e.totals(), ["10", "6", "2"]);
}

#[test]
fn r239_removing_a_formula_leaves_the_cells_empty_and_typing_works_again() {
    let mut e = calculated();
    let style = e.cell(TOTAL, 1);
    e.page.apply(vec![
        Operation::AddStyle { look: look() },
        Operation::SetStyle {
            at: style.clone(),
            style: Some(StyleId::made_by(0)),
        },
    ]);
    let remove = e.set_formula(TOTAL, None);
    e.one_step(vec![remove]);
    assert_eq!(e.totals(), ["", "", ""]);
    assert_eq!(e.sum(), "0");
    assert!((0..3).all(|row| matches!(e.now().get(row, TOTAL).unwrap().value(), Some(Value::Empty))));
    assert_eq!(e.now().get(1, TOTAL).unwrap().style, Some(StyleId(1)));
    let orders = e.orders;
    assert_eq!(outlined(&mut e.page, orders), []);
    e.page.apply(vec![Operation::SetValue {
        at: style,
        value: Value::number(7.0),
    }]);
    e.add(4.0);
    assert_eq!(e.totals(), ["", "7", "", ""]);
}

#[test]
fn r239_setting_the_same_formula_or_removing_none_changes_nothing() {
    let mut e = calculated();
    let before = e.print();
    let changes = e.formula(Some(FORMULA));
    assert_eq!(e.print(), before);
    e.undo(&changes);
    assert_eq!(e.print(), before);
    let mut e = plain(3);
    let before = e.print();
    e.formula(None);
    assert_eq!(e.print(), before);
}

#[test]
fn r239_an_empty_table_keeps_the_formula_for_its_first_row() {
    let mut e = plain(0);
    let set = e.set_formula(TOTAL, Some(FORMULA));
    e.one_step(vec![set]);
    let added = e.add(5.0);
    assert_eq!(e.totals(), ["10"]);
    assert_eq!(e.sum(), "10");
    e.undo(&added);
    let change = e.set_formula(TOTAL, Some("=[@Qty]+1"));
    e.one_step(vec![change]);
    let added = e.add(5.0);
    assert_eq!(e.totals(), ["6"]);
    e.undo(&added);
    let remove = e.set_formula(TOTAL, None);
    e.one_step(vec![remove]);
    e.add(5.0);
    assert_eq!(e.totals(), [""]);
}

#[test]
fn r239_a_formula_that_doesnt_read_and_a_field_not_there_are_refused() {
    let mut e = calculated();
    let before = e.print();
    let set = e.set_formula(TOTAL, Some("=1+"));
    let in_field = refused(&mut e.page, vec![set]);
    let at = e.page.cell(e.rates, 5, 5);
    let in_cell = refused(&mut e.page, vec![Operation::SetFormula { at, text: "=1+".into() }]);
    assert_eq!(in_field, in_cell);
    let set = e.set_formula(FieldId(9), Some(FORMULA));
    assert_eq!(refused(&mut e.page, vec![set]), EngineError::MissingField);
    let set = e.set_formula(FieldId(9), None);
    assert_eq!(refused(&mut e.page, vec![set]), EngineError::MissingField);
    assert_eq!(e.print(), before);
}

#[test]
fn r239_a_field_that_reads_itself_is_a_cycle_as_in_a_cell() {
    let mut e = plain(3);
    e.formula(Some("=[@Total]+1"));
    assert_eq!(e.totals(), ["#CYCLE!", "#CYCLE!", "#CYCLE!"]);
    e.formula(Some(FORMULA));
    assert_eq!(e.totals(), ["10", "6", "2"]);
    same_as_fresh(&mut e.page);
}

// --- "A row added by any operation is calculated." ---

#[test]
fn r239_inserted_rows_are_calculated_and_a_blank_there_is_accepted() {
    let mut e = calculated();
    let mut styled = row("Cap", 4.0);
    styled[2].style = Some(StyleId::made_by(0));
    let insert = e.insert(1, vec![styled, row("Box", 6.0)]);
    e.one_step(vec![Operation::AddStyle { look: look() }, insert]);
    assert_eq!(e.totals(), ["10", "8", "12", "6", "2"]);
    assert_eq!(e.sum(), "38");
    assert_eq!(e.now().get(1, TOTAL).unwrap().style, Some(StyleId(1)));
    e.reads("=[@Qty]*Rates!A1");
}

#[test]
fn r239_rows_a_paste_or_a_fill_adds_are_calculated() {
    let mut e = calculated();
    let source = e
        .page
        .grid("Source", &[(0, 0, "Cap"), (0, 1, "4"), (1, 0, "Box"), (1, 1, "6")]);
    let orders = e.orders;
    e.one_step(vec![Operation::CopyCells {
        from: source,
        rows: (0, 1),
        columns: (0, 1),
        to: orders,
        at: (3, 0),
    }]);
    assert_eq!(e.totals(), ["10", "6", "2", "8", "12"]);
    e.one_step(vec![Operation::MoveCells {
        from: source,
        rows: (0, 0),
        columns: (0, 1),
        to: orders,
        at: (5, 0),
    }]);
    assert_eq!(e.totals(), ["10", "6", "2", "8", "12", "8"]);
    e.reads("=[@Qty]*Rates!A1");
}

#[test]
fn r239_sorted_and_reordered_and_deleted_rows_stay_calculated() {
    let mut e = calculated();
    let table = e.table.clone();
    e.one_step(vec![Operation::SortRows {
        table: table.clone(),
        field: TOTAL,
        descending: false,
    }]);
    assert_eq!(e.totals(), ["2", "6", "10"]);
    e.one_step(vec![Operation::ReorderRows {
        table: table.clone(),
        order: vec![1, 2, 0],
    }]);
    assert_eq!(e.totals(), ["6", "10", "2"]);
    e.one_step(vec![Operation::DeleteRows {
        table: table.clone(),
        at: 0,
        count: 3,
    }]);
    assert_eq!(e.totals(), Vec::<String>::new());
    e.add(7.0);
    assert_eq!(e.totals(), ["14"]);
}

// --- "A write to a calculated cell answers `calculated_field`, and so does
// taking its content away with `move_cells`; its style and validation can
// change." ---

#[test]
fn r239_a_write_to_a_calculated_cell_or_inside_it_is_refused() {
    let mut e = calculated();
    let at = e.cell(TOTAL, 1);
    let key = e.page.engine.document_mut().keys.intern("part");
    let inside = at.clone().then(Step::Key(key));
    let mut operations = vec![
        Operation::RemoveProperty { at: inside.clone() },
        Operation::RenameProperty {
            at: inside.clone(),
            name: "other".into(),
        },
        Operation::SetProperty {
            at: at.clone(),
            slot: Slot::empty(),
        },
        // The formula it has already.
        Operation::SetFormula {
            at: at.clone(),
            text: FORMULA.into(),
        },
    ];
    for at in [at.clone(), inside, at.then(Step::Item(0))] {
        operations.extend([
            Operation::SetValue {
                at: at.clone(),
                value: Value::number(1.0),
            },
            Operation::SetValue {
                at: at.clone(),
                value: Value::Empty,
            },
            Operation::SetFormula { at, text: "=1".into() },
        ]);
    }
    e.all_refused(operations);
}

#[test]
fn r239_an_inserted_row_with_content_in_a_calculated_field_is_refused() {
    let mut e = calculated();
    let with = |slot: Slot| {
        let mut cells = row("Cap", 4.0);
        cells[2] = slot;
        cells
    };
    let rows = [
        Slot::new(Value::number(1.0)),
        Slot::new(Value::text("")),
        formula_text("=1"),
        formula_text(FORMULA),
    ];
    let operations = rows
        .into_iter()
        .map(|slot| e.insert(3, vec![row("Box", 1.0), with(slot)]))
        .collect();
    e.all_refused(operations);
}

#[test]
fn r239_a_calculated_cells_style_and_validation_can_change() {
    let mut e = calculated();
    let at = e.cell(TOTAL, 1);
    let mut rule = Object::new();
    rule.set("n", Slot::new(Value::number(1.0))).unwrap();
    e.one_step(vec![
        Operation::AddStyle { look: look() },
        Operation::AddValidation { object: rule },
        Operation::SetStyle {
            at: at.clone(),
            style: Some(StyleId::made_by(0)),
        },
        Operation::SetValidation {
            at: at.clone(),
            validation: Some(ValidationId::made_by(1)),
        },
    ]);
    let slot = e.page.engine.document().peek(&at).unwrap();
    assert_eq!((slot.style, slot.validation), (Some(StyleId(1)), Some(ValidationId(1))));
    // They stay when the formula changes, and undo of a style change after a
    // formula change keeps the new formula.
    let style = e.page.apply(vec![Operation::SetStyle { at, style: None }]);
    e.formula(Some("=[@Qty]+1"));
    let reply = e.page.send(Request::Undo(style.record));
    assert!(matches!(reply, Reply::Undo(Ok(_))), "{reply:?}");
    assert_eq!(e.now().get(1, TOTAL).unwrap().style, Some(StyleId(1)));
    e.reads("=[@Qty]+1");
}

#[test]
fn r239_moving_a_calculated_cell_away_is_refused() {
    let mut e = calculated();
    let (orders, rates) = (e.orders, e.rates);
    let mv = |columns: (u32, u32), to: BlockId| Operation::MoveCells {
        from: orders,
        rows: (0, 1),
        columns,
        to,
        at: (8, 0),
    };
    e.all_refused(vec![mv((2, 2), rates), mv((0, 3), rates), mv((1, 2), orders)]);
    // A Grid gets the field names above the rows (R149).
    e.one_step(vec![mv((0, 1), rates)]);
    assert_eq!(result(&e.page, &e.page.cell(rates, 9, 1)), "5");
}

// --- "`copy_cells`, `fill` and `move_cells` into a Table skip calculated
// cells, and answer `calculated_field` when every cell they would write is
// one." ---

#[test]
fn r239_a_paste_over_plain_and_calculated_cells_fills_the_plain_ones() {
    let mut e = calculated();
    let source = e.page.grid(
        "Source",
        &[(0, 0, "40"), (0, 1, "41"), (0, 2, "42"), (1, 0, "50"), (1, 1, "51")],
    );
    let orders = e.orders;
    let copy = |columns, at| Operation::CopyCells {
        from: source,
        rows: (0, 1),
        columns,
        to: orders,
        at,
    };
    e.one_step(vec![copy((0, 2), (0, 1))]);
    assert_eq!(e.shown(QTY), ["40", "50", "1"]);
    assert_eq!(e.totals(), ["80", "100", "2"]);
    assert_eq!(e.shown(NOTE), ["42", "", ""]);
    // Over calculated cells only, also past the last row.
    e.all_refused(vec![copy((0, 0), (0, 2)), copy((0, 0), (2, 2)), copy((0, 0), (3, 2))]);
}

#[test]
fn r239_a_move_into_a_table_skips_calculated_cells() {
    let mut e = calculated();
    let source = e.page.grid("Source", &[(0, 0, "40"), (0, 1, "41"), (0, 2, "42")]);
    let orders = e.orders;
    let mv = |columns, at| Operation::MoveCells {
        from: source,
        rows: (0, 0),
        columns,
        to: orders,
        at,
    };
    e.all_refused(vec![mv((0, 0), (0, 2))]);
    e.one_step(vec![mv((0, 2), (0, 1))]);
    assert_eq!(e.shown(QTY)[0], "40");
    assert_eq!(e.totals()[0], "80");
    assert_eq!(e.shown(NOTE)[0], "42");
}

#[test]
fn r239_a_copy_from_a_calculated_cell_copies_its_formula() {
    let mut e = calculated();
    let (orders, summary) = (e.orders, e.summary);
    // Into the plain field Note, on the same rows.
    e.one_step(vec![Operation::CopyCells {
        from: orders,
        rows: (0, 2),
        columns: (2, 2),
        to: orders,
        at: (0, 3),
    }]);
    let copied = e.cell(NOTE, 0);
    let copied = text(&mut e.page, &copied);
    assert!(copied.starts_with("=[@Qty]*Rates!"), "{copied}");
    assert!(e.now().field_formula(NOTE).is_none());
    // Out of the Table, as a cell's formula goes today.
    let mut twin = plain(3);
    for row in 0..3 {
        let at = twin.cell(TOTAL, row);
        twin.page.apply(vec![Operation::SetFormula {
            at,
            text: FORMULA.into(),
        }]);
    }
    let out = Operation::CopyCells {
        from: orders,
        rows: (0, 0),
        columns: (2, 2),
        to: summary,
        at: (4, 4),
    };
    e.page.apply(vec![out.clone()]);
    twin.page.apply(vec![out]);
    let at = e.page.cell(summary, 5, 4);
    assert_eq!(text(&mut e.page, &at), text(&mut twin.page, &at));
    assert_eq!(result(&e.page, &at), result(&twin.page, &at));
}

#[test]
fn r239_a_fill_skips_calculated_cells() {
    let mut e = calculated();
    let orders = e.orders;
    let fill = |columns| Operation::Fill {
        block: orders,
        rows: (0, 0),
        columns,
        to: FillTo::Down,
        count: 2,
        mode: FillMode::Copy,
    };
    e.all_refused(vec![fill((2, 2))]);
    e.one_step(vec![fill((0, 2))]);
    assert_eq!(e.shown(QTY), ["5", "5", "5"]);
    assert_eq!(e.totals(), ["10", "10", "10"]);
    e.reads("=[@Qty]*Rates!A1");
}

// --- "The field's formula is rewritten wherever a cell's formula is." Each
// place, on a Table with rows and on one with none. ---

/// Does the change to a Table with three rows and to an empty one, with a
/// Total of `formula`: every cell reads `want` afterwards, a row added then
/// too, and undo gives everything back.
fn rewritten(formula: &str, want: &str, change: impl Fn(&Example) -> Vec<Operation>) {
    for rows in [3, 0] {
        let mut e = plain(rows);
        e.formula(Some(formula));
        let operations = change(&e);
        let changes = e.one_step(operations);
        e.add(4.0);
        e.reads(want);
        let texts = e.texts(TOTAL);
        assert_eq!(texts.len(), rows + 2);
        // Undone out of order: the row added since is rewritten back too.
        e.undo(&changes);
        e.reads(formula);
    }
}

#[test]
fn r239_an_inserted_line_moves_what_the_formula_reads() {
    rewritten("=[@Qty]*Rates!A1", "=[@Qty]*Rates!A3", |e| {
        vec![Operation::InsertLines {
            block: e.rates,
            axis: Axis::Rows,
            at: 0,
            count: 2,
        }]
    });
    rewritten("=TESTSUM(Rates!$A$1:B2)", "=TESTSUM(Rates!$A$1:C2)", |e| {
        vec![Operation::InsertLines {
            block: e.rates,
            axis: Axis::Columns,
            at: 1,
            count: 1,
        }]
    });
}

#[test]
fn r239_a_deleted_line_the_formula_reads_leaves_ref_errors_until_undo() {
    for rows in [3, 0] {
        let mut e = plain(rows);
        e.formula(Some(FORMULA));
        let delete = Operation::DeleteLines {
            block: e.rates,
            axis: Axis::Rows,
            at: 0,
            count: 1,
        };
        let changes = e.one_step(vec![delete]);
        let added = e.add(4.0);
        assert!(e.totals().iter().all(|shown| shown == "#REF!"), "{:?}", e.totals());
        e.undo(&added);
        e.undo(&changes);
        e.add(4.0);
        assert_eq!(e.totals().last().unwrap(), "8");
        e.reads("=[@Qty]*Rates!A1");
    }
}

#[test]
fn r239_a_cut_and_pasted_cell_is_followed() {
    rewritten("=[@Qty]*Rates!A1", "=[@Qty]*Rates!D5", |e| {
        vec![Operation::MoveCells {
            from: e.rates,
            rows: (0, 0),
            columns: (0, 0),
            to: e.rates,
            at: (4, 3),
        }]
    });
}

#[test]
fn r239_a_renamed_field_block_and_name_are_followed() {
    rewritten("=[@Qty]*Rates!A1", "=[@Qty]*Prices!A1", |e| {
        vec![Operation::RenameBlock {
            block: e.rates,
            name: "Prices".into(),
        }]
    });
    for rows in [3, 0] {
        let mut e = plain(rows);
        e.formula(Some(FORMULA));
        let table = e.table.clone();
        e.one_step(vec![Operation::RenameField {
            table,
            field: QTY,
            name: "Amount".into(),
        }]);
        e.add(4.0);
        assert_eq!(e.totals().last().unwrap(), "8");
        e.reads("=[@Amount]*Rates!A1");
    }
    let mut e = plain(0);
    let made = e.page.apply(vec![Operation::AddName {
        name: "Rate".into(),
        content: Named::Value(Slot::new(Value::number(7.0))),
    }]);
    let [Made::Name(name)] = made.made[..] else {
        panic!("{:?}", made.made)
    };
    e.formula(Some("=[@Qty]*Rate"));
    e.one_step(vec![Operation::RenameName {
        name,
        to: "Factor".into(),
    }]);
    e.add(2.0);
    assert_eq!(e.totals(), ["14"]);
    e.reads("=[@Qty]*Factor");
}

#[test]
fn r239_a_name_defined_after_the_formula_is_bound() {
    let later = |name: &str| Operation::AddName {
        name: name.into(),
        content: Named::Value(Slot::new(Value::number(7.0))),
    };
    for rows in [3, 0] {
        let mut e = plain(rows);
        e.formula(Some("=[@Qty]*Later"));
        assert!(e.totals().iter().all(|shown| shown == "#NAME?"));
        e.one_step(vec![later("Later")]);
        e.add(2.0);
        assert_eq!(e.totals().last().unwrap(), "14");
        e.reads("=[@Qty]*Later");
        // A block, too.
        let mut e = plain(rows);
        e.formula(Some("=[@Qty]*Later!A1"));
        e.page.grid("Later", &[(0, 0, "3")]);
        e.add(2.0);
        assert_eq!(e.totals().last().unwrap(), "6");
        e.reads("=[@Qty]*Later!A1");
    }
}

#[test]
fn r239_a_renamed_property_is_followed() {
    for rows in [3, 0] {
        let mut e = plain(rows);
        let key = e.page.engine.document_mut().keys.intern("rate");
        let at = Address::block(e.rates).then(Step::Key(key));
        e.page.apply(vec![Operation::SetProperty {
            at: at.clone(),
            slot: Slot::new(Value::number(3.0)),
        }]);
        e.formula(Some("=[@Qty]*Rates.rate"));
        e.one_step(vec![Operation::RenameProperty {
            at,
            name: "price".into(),
        }]);
        e.add(4.0);
        assert_eq!(e.totals().last().unwrap(), "12");
        e.reads("=[@Qty]*Rates.price");
    }
}

#[test]
fn r239_a_deleted_field_the_formula_reads_is_a_ref_error_until_undo() {
    let mut e = calculated();
    let table = e.table.clone();
    let changes = e.one_step(vec![Operation::DeleteFields {
        table: table.clone(),
        fields: vec![QTY],
    }]);
    assert_eq!(e.totals(), ["#REF!", "#REF!", "#REF!"]);
    let insert = e.insert(3, vec![vec![Slot::empty(), Slot::empty(), Slot::empty()]]);
    let added = e.page.apply(vec![insert]);
    assert_eq!(e.totals().len(), 4);
    assert_eq!(e.totals()[3], "#REF!");
    e.undo(&added);
    e.undo(&changes);
    assert_eq!(e.totals(), ["10", "6", "2"]);
    // The calculated field itself, and its undo.
    e.one_step(vec![Operation::DeleteFields {
        table,
        fields: vec![TOTAL],
    }]);
    assert_eq!(e.now().field_formulas().count(), 0);
}

#[test]
fn r239_a_copied_block_has_the_formula_pointing_at_the_copy() {
    for rows in [3, 0] {
        let mut e = plain(rows);
        e.formula(Some("=[@Qty]/TESTSUM(Orders[Qty])+Rates!A1"));
        let (orders, rates) = (e.orders, e.rates);
        // On its own, and as a group with the block it reads.
        let made = e.page.apply(vec![
            Operation::CopyBlock {
                block: orders,
                name: "Copy".into(),
                layout: layout(8.0),
            },
            Operation::CopyBlocks {
                copies: vec![
                    BlockCopy {
                        block: orders,
                        name: "Copy2".into(),
                        layout: layout(16.0),
                    },
                    BlockCopy {
                        block: rates,
                        name: "Rates2".into(),
                        layout: layout(24.0),
                    },
                ],
            },
        ]);
        let ids: Vec<BlockId> = made
            .made
            .iter()
            .filter_map(|made| match made {
                Made::Block(id) => Some(*id),
                _ => None,
            })
            .collect();
        for (id, want) in ids.into_iter().zip([
            "=[@Qty]/TESTSUM(Copy[Qty])+Rates!A1",
            "=[@Qty]/TESTSUM(Copy2[Qty])+Rates2!A1",
        ]) {
            let table = Address::block(id).then(Step::Key(e.page.data));
            e.page.apply(vec![Operation::InsertRows {
                table: table.clone(),
                at: rows,
                rows: vec![row("New", 9.0)],
            }]);
            assert_eq!(field_text(&e.page, &table, TOTAL), want);
            for row in 0..=rows as u32 {
                let at = table.clone().then(Step::Field(TOTAL, row));
                assert_eq!(text(&mut e.page, &at), want);
            }
        }
        e.reads("=[@Qty]/TESTSUM(Orders[Qty])+Rates!A1");
    }
}

// --- "In a locked block `set_field_formula` answers `block_locked`, and
// added rows are still calculated." ---

#[test]
fn r239_a_locked_block_keeps_its_formula_and_calculates_added_rows() {
    let mut e = calculated();
    let key = e.page.engine.document_mut().keys.intern("_locked");
    let orders = e.orders;
    e.page.apply(vec![Operation::SetProperty {
        at: Address::block(orders).then(Step::Key(key)),
        slot: Slot::new(Value::boolean(true)),
    }]);
    for text in [Some("=1"), None] {
        let set = e.set_formula(TOTAL, text);
        assert_eq!(refused(&mut e.page, vec![set]), EngineError::BlockLocked);
    }
    let insert = e.insert(3, vec![row("New", 4.0)]);
    e.one_step(vec![insert]);
    assert_eq!(e.totals(), ["10", "6", "2", "8"]);
    let source = e.page.grid("Source", &[(0, 0, "Cap"), (0, 1, "6"), (0, 2, "=1")]);
    e.one_step(vec![Operation::CopyCells {
        from: source,
        rows: (0, 0),
        columns: (0, 1),
        to: orders,
        at: (4, 0),
    }]);
    let table = e.table.clone();
    e.one_step(vec![Operation::DeleteRows { table, at: 0, count: 1 }]);
    assert_eq!(e.totals(), ["6", "2", "8", "12"]);
    // A formula that would land on a calculated cell is skipped there, so
    // the lock has nothing to refuse.
    e.one_step(vec![Operation::CopyCells {
        from: source,
        rows: (0, 0),
        columns: (0, 2),
        to: orders,
        at: (0, 0),
    }]);
    assert_eq!(e.totals(), ["12", "2", "8", "12"]);
    e.reads("=[@Qty]*Rates!A1");
}

// --- "This adds the engine error kind `calculated_field`." ---

#[test]
fn r239_the_error_kind_is_calculated_field() {
    assert_eq!(EngineError::CalculatedField.kind().model_name(), "calculated_field");
}

// --- The rest of the brief's cases: a whole Table replaced, several
// operations in one transaction, a Table inside an Object, the file. ---

#[test]
fn r239_a_whole_table_set_brings_its_own_field_formulas() {
    let mut e = calculated();
    // Without: the new Table's cells are plain.
    let set = e.replace(orders_table(2));
    e.one_step(vec![set]);
    assert_eq!(e.totals(), ["", ""]);
    // With, as text to compile, and with no rows.
    for rows in [2, 0] {
        let table = orders_table(rows)
            .with_field_formulas(vec![(TOTAL, Input::Text("=[@Qty]*Rates!B2".into()))])
            .unwrap();
        let set = e.replace(table);
        e.one_step(vec![set]);
        e.add(1.0);
        assert_eq!(e.totals(), [&["50", "30"][..rows], &["10"]].concat());
        e.reads("=[@Qty]*Rates!B2");
    }
    // Its formula names its own fields, not those of the Table it replaces.
    let mut table = Table::new(&["Total", "Price"]).unwrap();
    table
        .insert_row(0, vec![Slot::empty(), Slot::new(Value::number(4.0))])
        .unwrap();
    let table = table
        .with_field_formulas(vec![(FieldId(0), Input::Text("=[@Price]*Orders[Price][1]".into()))])
        .unwrap();
    let set = e.replace(table.clone());
    e.one_step(vec![set]);
    assert_eq!(e.shown(FieldId(0)), ["16"]);
    // In a block made in the same transaction, too.
    let made = e.page.apply(vec![
        Operation::AddBlock,
        Operation::SetProperty {
            at: Address::block(BlockId::made_by(0)).then(Step::Key(e.page.data)),
            slot: Slot::new(table.into()),
        },
    ]);
    let [Made::Block(id)] = made.made[..] else {
        panic!("{:?}", made.made)
    };
    let at = Address::block(id).then(Step::Key(e.page.data));
    assert_eq!(shown(&e.page, &at, FieldId(0)), ["16"]);
    // One whose formula doesn't read is refused.
    let table = orders_table(0)
        .with_field_formulas(vec![(TOTAL, Input::Text("=1+".into()))])
        .unwrap();
    let set = e.replace(table);
    assert_eq!(refused(&mut e.page, vec![set]).kind().model_name(), "invalid_formula");
}

#[test]
fn r239_operations_in_one_transaction_see_the_ones_before_them() {
    let mut e = plain(1);
    let at = e.cell(TOTAL, 0);
    let write = Operation::SetValue {
        at,
        value: Value::number(1.0),
    };
    let (set, remove) = (e.set_formula(TOTAL, Some(FORMULA)), e.set_formula(TOTAL, None));
    let before = e.print();
    assert_eq!(
        refused(&mut e.page, vec![set.clone(), write.clone()]),
        EngineError::CalculatedField
    );
    assert_eq!(e.print(), before);
    let insert = e.insert(1, vec![row("New", 4.0)]);
    e.one_step(vec![
        write.clone(),
        set.clone(),
        insert,
        Operation::InsertLines {
            block: e.rates,
            axis: Axis::Rows,
            at: 0,
            count: 1,
        },
    ]);
    assert_eq!(e.totals(), ["10", "8"]);
    e.reads("=[@Qty]*Rates!A2");
    e.one_step(vec![remove, write]);
    assert_eq!(e.totals(), ["1", ""]);
}

#[test]
fn r239_a_table_inside_an_object_has_calculated_fields() {
    let mut e = plain(3);
    let key = |e: &mut Example, name: &str| Step::Key(e.page.engine.document_mut().keys.intern(name));
    let held = Address::block(e.rates).then(key(&mut e, "box"));
    let table = held.clone().then(key(&mut e, "lines"));
    let mut object = Object::new();
    object.set("lines", Slot::new(orders_table(0).into())).unwrap();
    e.page.apply(vec![Operation::SetProperty {
        at: held,
        slot: Slot::new(object.into()),
    }]);
    e.table = table;
    let set = e.set_formula(TOTAL, Some("=Rates.box.lines[@Qty]*Rates!A1"));
    e.one_step(vec![set]);
    let insert = Operation::InsertLines {
        block: e.rates,
        axis: Axis::Rows,
        at: 0,
        count: 1,
    };
    e.one_step(vec![insert]);
    e.add(4.0);
    assert_eq!(e.totals(), ["8"]);
    e.reads("=Rates.box.lines[@Qty]*Rates!A2");
    let at = e.cell(TOTAL, 0);
    e.all_refused(vec![Operation::SetValue {
        at,
        value: Value::Empty,
    }]);
}

#[test]
fn r239_the_undo_record_keeps_the_formula_once() {
    let mut table = Table::new(&["Item", "Qty", "Total", "Note"]).unwrap();
    for at in 0..2_000 {
        table.insert_row(at, row("Pen", at as f64)).unwrap();
    }
    let mut e = plain(0);
    let set = e.replace(table);
    e.page.apply(vec![set]);
    for text in [Some(FORMULA), Some("=[@Qty]+1"), None] {
        let set = e.set_formula(TOTAL, text);
        let changes = e.one_step(vec![set]);
        assert!(changes.record.len() < 1_000, "{} bytes", changes.record.len());
    }
    e.formula(Some(FORMULA));
    assert!(e.add(1.0).record.len() < 1_000);
    let insert = Operation::InsertLines {
        block: e.rates,
        axis: Axis::Rows,
        at: 0,
        count: 1,
    };
    assert!(e.one_step(vec![insert]).record.len() < 1_000);
}

#[test]
fn r239_an_undo_that_no_longer_fits_is_refused() {
    let mut e = plain(3);
    let set = e.formula(Some(FORMULA));
    // A row more than the record was made with.
    let added = e.add(1.0);
    let before = e.print();
    let reply = e.page.send(Request::Undo(set.record.clone()));
    assert!(
        matches!(reply, Reply::Undo(Err(EngineError::RecordMismatch))),
        "{reply:?}"
    );
    assert_eq!(e.print(), before);
    e.undo(&added);
    e.formula(Some("=1"));
    let reply = e.page.send(Request::Undo(set.record));
    assert!(
        matches!(reply, Reply::Undo(Err(EngineError::RecordMismatch))),
        "{reply:?}"
    );
}

#[test]
fn r239_the_file_keeps_the_formula_once_with_and_without_results() {
    let functions = super::recalc::functions();
    for with_results in [false, true] {
        for rows in [3, 0] {
            let mut e = plain(rows);
            e.formula(Some(FORMULA));
            let saved = save(e.page.engine.document(), &functions, with_results, &KeptFile::default());
            let (mut back, _, _) = open(&saved.bytes, &functions).unwrap();
            back.recalc(&functions);
            assert_eq!(fingerprint(&mut back), e.print());
            let again = save(&back, &functions, with_results, &KeptFile::default());
            assert_eq!(again.bytes, saved.bytes);
            // The opened Table adds calculated rows.
            e.page.engine = Engine::over(back, functions.clone(), || 0.0);
            e.add(4.0);
            assert_eq!(e.totals().last().unwrap(), "8");
        }
    }
}

/// Every byte of the chunk that holds the Tables changed in turn: the file
/// is refused as damaged, or opens to a document whose calculated cells all
/// have their field's formula (the print checks it). Nothing panics.
#[test]
fn r239_a_damaged_calculated_table_is_refused_or_reads_whole() {
    let functions = super::recalc::functions();
    let mut page = golden_page();
    let doc = page.engine.document_mut();
    let saved = save(doc, &functions, false, &KeptFile::default()).bytes;
    let chunks = frame(&saved).unwrap().chunks;
    let blocks = chunks.iter().position(|chunk| &chunk.tag == b"BLCK").unwrap();
    let raw = chunks[blocks].raw().unwrap().to_vec();
    let mut opened = 0;
    for at in 0..raw.len() {
        for change in [1u8, 2, 64] {
            let mut changed = raw.clone();
            changed[at] ^= change;
            let mut chunks = chunks.clone();
            chunks[blocks] = Chunk::new(*b"BLCK", chunks[blocks].flags, &changed);
            if let Ok((mut doc, _, _)) = open(&write(&chunks), &functions) {
                doc.recalc(&functions);
                fingerprint(&mut doc);
                opened += 1;
            }
        }
    }
    assert!(opened > 0 && opened < raw.len() * 3, "{opened} of {}", raw.len() * 3);
}

/// For the golden file: the example, and a Table with no rows whose field
/// reads it.
pub(super) fn golden_page() -> Page {
    let mut e = calculated();
    let block = e.page.grid("Later", &[]);
    let table = Address::block(block).then(Step::Key(e.page.data));
    e.page.apply(vec![
        Operation::SetProperty {
            at: table.clone(),
            slot: Slot::new(orders_table(0).into()),
        },
        Operation::SetFieldFormula {
            table,
            field: NOTE,
            text: Some("=TESTSUM(Orders[Total])*[@Qty]".into()),
        },
    ]);
    e.page
}

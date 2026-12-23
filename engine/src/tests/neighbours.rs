//! R241 and R242: `PREVIOUS([@Field])`, `NEXT([@Field])` and a Table's
//! opening row. One or more tests for each sentence of the two rules. Every
//! case goes through the byte API.

use super::copy_block::{refused, text};
use super::fingerprint::fingerprint;
use super::line_validations::{check, rule};
use super::wire::Page;
use crate::file::{KeptFile, open, save};
use crate::filters::{FilterOp, RowFilter};
use crate::*;

/// Every result is what a recalculation from nothing gives, with the same
/// functions the page runs on.
fn same_as_fresh(page: &mut Page) {
    let mut fresh = page.engine.document().clone();
    fresh.invalidate();
    fresh.recalc(&crate::shapes::shaped());
    assert_eq!(fingerprint(page.engine.document_mut()), fingerprint(&mut fresh));
}

const DAY: FieldId = FieldId(0);
const AMOUNT: FieldId = FieldId(1);
const BALANCE: FieldId = FieldId(2);

const RUNNING: &str = "=PREVIOUS([@Balance])+[@Amount]";

/// Log (Day, Amount, Balance) with Amount 1, 2, 3, 4 and Balance
/// calculated, and a Grid Sums.
struct Log {
    page: Page,
    log: BlockId,
    sums: BlockId,
    table: Address,
}

impl Log {
    fn new(balance: &str) -> Log {
        let mut log = Log::plain();
        log.formula(balance);
        log
    }

    fn plain() -> Log {
        let mut page = Page::with_functions(crate::shapes::shaped());
        let log = page.grid("Log", &[]);
        let sums = page.grid("Sums", &[(0, 0, "7"), (1, 0, "=A1*10")]);
        let table = Address::block(log).then(Step::Key(page.data));
        let mut held = Table::new(&["Day", "Amount", "Balance"]).unwrap();
        for at in 0..4 {
            held.insert_row(at, row(at as f64 + 1.0)).unwrap();
        }
        page.apply(vec![Operation::SetProperty {
            at: table.clone(),
            slot: Slot::new(held.into()),
        }]);
        Log { page, log, sums, table }
    }

    fn cell(&self, field: FieldId, row: u32) -> Address {
        self.table.clone().then(Step::Field(field, row))
    }

    fn property(&mut self, names: &[&str]) -> Address {
        let keys = &mut self.page.engine.document_mut().keys;
        let mut at = Address::block(self.log);
        for name in names {
            at = at.then(Step::Key(keys.intern(name)));
        }
        at
    }

    fn calculated(&self, field: FieldId, text: &str) -> Operation {
        Operation::SetFieldFormula {
            table: self.table.clone(),
            field,
            text: Some(text.into()),
        }
    }

    fn formula(&mut self, text: &str) {
        let set = self.calculated(BALANCE, text);
        self.page.apply(vec![set]);
    }

    /// Sets the opening row, whole.
    fn opening(&mut self, entries: &[(&str, f64)]) -> Changes {
        let at = self.property(&["_opening"]);
        let mut held = Object::new();
        for (name, value) in entries {
            held.set(name, Slot::new(Value::number(*value))).unwrap();
        }
        self.one_step(vec![Operation::SetProperty {
            at,
            slot: Slot::new(held.into()),
        }])
    }

    fn insert(&self, at: usize, amount: f64) -> Operation {
        Operation::InsertRows {
            table: self.table.clone(),
            at,
            rows: vec![row(amount)],
        }
    }

    fn balances(&self) -> Vec<String> {
        let doc = self.page.engine.document();
        let Some(Value::Table(held)) = doc.peek(&self.table).unwrap().value().cloned() else {
            panic!("a Table");
        };
        (0..held.row_count() as u32)
            .map(|row| self.shown(&self.cell(BALANCE, row)))
            .collect()
    }

    fn shown(&self, at: &Address) -> String {
        match self.page.engine.document().result(at).unwrap().value {
            Value::Literal(Literal::Number(n)) => n.to_string(),
            Value::Literal(Literal::Text(text)) => text.to_string(),
            Value::Literal(Literal::Boolean(flag)) => flag.to_string(),
            Value::Error(error) => error.kind.model_name().to_string(),
            Value::Empty => String::new(),
            other => format!("{other:?}"),
        }
    }

    fn text(&mut self, at: &Address) -> String {
        text(&mut self.page, at)
    }

    /// Applies one transaction, checks it against a fresh recalculation, and
    /// that its undo and redo give back the document before and after it.
    fn one_step(&mut self, operations: Vec<Operation>) -> Changes {
        let before = fingerprint(self.page.engine.document_mut());
        let changes = self.page.apply(operations);
        let after = fingerprint(self.page.engine.document_mut());
        same_as_fresh(&mut self.page);
        assert!(matches!(
            self.page.send(Request::Undo(changes.record.clone())),
            Reply::Undo(Ok(_))
        ));
        assert_eq!(fingerprint(self.page.engine.document_mut()), before);
        same_as_fresh(&mut self.page);
        assert!(matches!(
            self.page.send(Request::Redo(changes.record.clone())),
            Reply::Redo(Ok(_))
        ));
        assert_eq!(fingerprint(self.page.engine.document_mut()), after);
        changes
    }

    /// The error a text answers as Balance's formula, nothing changed.
    fn refused(&mut self, text: &str) -> EngineError {
        let set = self.calculated(BALANCE, text);
        refused(&mut self.page, vec![set])
    }

    fn cut(&self, rows: (u32, u32), columns: (u32, u32), to: BlockId, at: (u32, u32)) -> Operation {
        Operation::MoveCells {
            from: self.log,
            rows,
            columns,
            to,
            at,
        }
    }
}

fn row(amount: f64) -> Vec<Slot> {
    vec![Slot::empty(), Slot::new(Value::number(amount)), Slot::empty()]
}

// --- R241: "is the field's cell one row above the formula's own row, and
// NEXT one row below. A second argument is how many rows" ---

#[test]
fn r241_previous_and_next_read_the_rows_beside_the_formulas_own() {
    let mut log = Log::new("=PREVIOUS([@Amount])");
    assert_eq!(log.balances(), ["", "1", "2", "3"]);
    log.formula("=NEXT([@Amount])");
    assert_eq!(log.balances(), ["2", "3", "4", ""]);
    log.formula("=PREVIOUS([@Amount], 2)");
    assert_eq!(log.balances(), ["", "", "1", "2"]);
    log.formula("=NEXT([@Amount], 3)");
    assert_eq!(log.balances(), ["4", "", "", ""]);
    log.formula(RUNNING);
    assert_eq!(log.balances(), ["1", "3", "6", "10"]);
    log.formula("=NEXT([@Balance])+[@Amount]");
    assert_eq!(log.balances(), ["10", "9", "7", "4"]);
    same_as_fresh(&mut log.page);
}

#[test]
fn r241_a_cell_of_a_plain_field_takes_them_too() {
    let mut log = Log::plain();
    let at = log.cell(BALANCE, 2);
    log.page.apply(vec![Operation::SetFormula {
        at: at.clone(),
        text: "=PREVIOUS([@Amount])*NEXT([@Amount])".into(),
    }]);
    assert_eq!(log.shown(&at), "8");
}

// --- "The first argument is one same-row field and nothing else. Any other
// argument answers `invalid_neighbour`" ---

#[test]
fn r241_any_other_argument_is_refused() {
    let mut log = Log::plain();
    for text in [
        "=PREVIOUS()",
        "=PREVIOUS(5)",
        "=PREVIOUS(A1)",
        "=PREVIOUS(Log[Amount])",
        "=PREVIOUS(Log[@Amount])",
        "=PREVIOUS(([@Amount]))",
        "=PREVIOUS([@Amount]+1)",
        "=PREVIOUS(PREVIOUS([@Amount]))",
        "=PREVIOUS([@Amount],)",
        "=PREVIOUS([@Amount],0)",
        "=PREVIOUS([@Amount],00)",
        "=PREVIOUS([@Amount],-1)",
        "=PREVIOUS([@Amount],1.5)",
        "=PREVIOUS([@Amount],1+1)",
        "=PREVIOUS([@Amount],[@Amount])",
        "=PREVIOUS([@Amount],\"2\")",
        "=PREVIOUS([@Amount],1,2)",
        "=1+NEXT(5)",
        "=IF(TRUE,NEXT([@Amount],0),1)",
    ] {
        assert_eq!(log.refused(text), EngineError::InvalidNeighbour, "{text}");
    }
    // A text that isn't finished, a field that isn't there, a distance no
    // Table has.
    for text in [
        "=PREVIOUS(",
        "=PREVIOUS([@Amount]",
        "=PREVIOUS([@Amount], 2",
        "=NEXT([@Amount",
    ] {
        assert_eq!(log.refused(text), EngineError::InvalidFormula, "{text}");
    }
    assert_eq!(log.refused("=PREVIOUS([@Nope])"), EngineError::MissingField);
    assert_eq!(
        log.refused("=PREVIOUS([@Amount], 99999999999)"),
        EngineError::OutOfRange
    );
    // In a rule as well.
    let mut held = Object::new();
    held.set("value", super::wire::formula_text("=PREVIOUS(A1)")).unwrap();
    let add = Operation::AddValidation { object: held };
    assert_eq!(refused(&mut log.page, vec![add]), EngineError::InvalidNeighbour);
}

// --- "known before anything is calculated and never volatile" ---

#[test]
fn r241_only_what_the_change_reaches_is_recalculated() {
    let mut log = Log::new("=PREVIOUS([@Amount])*2");
    let set = |at: Address| {
        Transaction::new(vec![Operation::SetValue {
            at,
            value: Value::number(9.0),
        }])
    };
    let functions = crate::shapes::shaped();
    let at = log.cell(AMOUNT, 1);
    let doc = log.page.engine.document_mut();
    doc.apply(set(at), &functions).unwrap();
    assert!(doc.calc.volatile.is_empty());
    let third = log.cell(BALANCE, 2);
    assert_eq!(log.balances(), ["0", "2", "18", "6"]);
    // The third row alone reads the second's Amount.
    let readers = log.page.engine.document().dependents(&log.cell(AMOUNT, 1));
    let readers: Vec<Address> = readers.iter().map(|who| who.address().clone()).collect();
    assert_eq!(readers, [third]);
}

// --- "They count rows by position, those a filter hides included, so after a
// sort, an insert or a delete they read the new neighbour" ---

#[test]
fn r241_rows_added_deleted_and_sorted_give_new_neighbours() {
    let mut log = Log::new(RUNNING);
    for (at, want) in [
        (0, vec!["100", "101", "103", "106", "110"]),
        (3, vec!["100", "101", "103", "203", "206", "210"]),
        (6, vec!["100", "101", "103", "203", "206", "210", "310"]),
    ] {
        let insert = log.insert(at, 100.0);
        log.one_step(vec![insert]);
        assert_eq!(log.balances(), want);
    }
    let table = log.table.clone();
    log.one_step(vec![Operation::DeleteRows {
        table: table.clone(),
        at: 0,
        count: 1,
    }]);
    assert_eq!(log.balances(), ["1", "3", "103", "106", "110", "210"]);
    log.one_step(vec![Operation::SortRows {
        table: table.clone(),
        field: AMOUNT,
        descending: true,
    }]);
    assert_eq!(log.balances(), ["100", "200", "204", "207", "209", "210"]);
    log.one_step(vec![Operation::DeleteRows { table, at: 0, count: 6 }]);
    assert!(log.balances().is_empty());
    let insert = log.insert(0, 5.0);
    log.one_step(vec![insert]);
    assert_eq!(log.balances(), ["5"]);
}

#[test]
fn r241_the_last_rows_next_hears_a_row_added_and_taken_away() {
    let mut log = Log::new("=NEXT([@Amount])");
    let insert = log.insert(4, 50.0);
    log.one_step(vec![insert]);
    assert_eq!(log.balances(), ["2", "3", "4", "50", ""]);
    let at = log.cell(AMOUNT, 4);
    log.one_step(vec![Operation::SetValue {
        at,
        value: Value::number(60.0),
    }]);
    assert_eq!(log.balances()[3], "60");
}

#[test]
fn r241_a_filter_changes_nothing() {
    let mut log = Log::new(RUNNING);
    let before = log.balances();
    let table = log.table.clone();
    log.one_step(vec![Operation::SetFilters {
        table,
        filters: vec![RowFilter {
            field: AMOUNT,
            op: FilterOp::More,
            value: Value::number(3.0),
        }],
    }]);
    assert_eq!(log.balances(), before);
}

// --- "Where there is no row they read Empty" ---

#[test]
fn r241_no_row_there_reads_empty_as_a_blank_cell_does() {
    let mut log = Log::plain();
    for (text, first) in [
        ("=ISBLANK(PREVIOUS([@Amount]))", "true"),
        ("=PREVIOUS([@Amount])=\"\"", "true"),
        ("=PREVIOUS([@Amount])+5", "5"),
        ("=SUM(PREVIOUS([@Amount]),[@Amount])", "1"),
        ("=COUNT(PREVIOUS([@Amount]))", "0"),
        ("=COUNTA(PREVIOUS([@Amount]))", "0"),
        ("=MAX(PREVIOUS([@Amount]),-3)", "-3"),
        ("=IF(TRUE,PREVIOUS([@Amount]))", ""),
        ("=IFERROR(PREVIOUS([@Amount]),9)", ""),
        // No cell is there, so there is no row to name.
        ("=ROW(PREVIOUS([@Amount]))", "#REF!"),
    ] {
        log.formula(text);
        assert_eq!(log.balances()[0], first, "{text}");
        same_as_fresh(&mut log.page);
    }
    log.formula("=ROW(PREVIOUS([@Amount]))");
    assert_eq!(log.balances()[1..], ["1", "2", "3"]);
}

// --- "Outside a Table they answer `outside_table`" ---

#[test]
fn r241_outside_a_table_they_are_refused_and_so_is_a_same_row_field() {
    let mut log = Log::plain();
    let grid = log.page.cell(log.sums, 3, 3);
    let (total, layout) = (log.property(&["total"]), log.property(&["_layout"]));
    for text in ["=PREVIOUS([@Amount])", "=NEXT([@Amount], 2)", "=[@Amount]"] {
        // R153: a property of the Table's own block is on none of its rows.
        for at in [&grid, &total, &layout] {
            let set = Operation::SetFormula {
                at: at.clone(),
                text: text.into(),
            };
            let slot = Slot {
                input: Input::Text(text.into()),
                ..Slot::empty()
            };
            assert_eq!(refused(&mut log.page, vec![set]), EngineError::OutsideTable, "{text}");
            if at != &grid {
                let put = Operation::SetProperty { at: at.clone(), slot };
                assert_eq!(refused(&mut log.page, vec![put]), EngineError::OutsideTable);
            }
        }
    }
}

// --- "In a rule or a look the field is kept by name" ---

#[test]
fn r241_a_rule_reads_the_row_above_each_cell_it_checks() {
    let mut log = Log::plain();
    let id = rule(
        &mut log.page,
        &[
            ("allow", "decimal"),
            ("op", "at_least"),
            ("value", "=PREVIOUS([@Amount])"),
        ],
    );
    let table = log.table.clone();
    log.page.apply(vec![Operation::SetLineValidation {
        at: table,
        axis: crate::lines::Axis::Columns,
        line: 1,
        validation: Some(id),
    }]);
    let passes = |log: &mut Log| -> Vec<bool> {
        (0..4)
            .map(|row| {
                let at = log.cell(AMOUNT, row);
                check(&log.page, &at) == "pass"
            })
            .collect()
    };
    assert_eq!(passes(&mut log), [true; 4]);
    let at = log.cell(AMOUNT, 1);
    log.page.apply(vec![Operation::SetValue {
        at,
        value: Value::number(9.0),
    }]);
    assert_eq!(passes(&mut log), [true, true, false, true]);
    // R242: the first row's is the opening entry, heard when it comes.
    log.opening(&[("f1", 5.0)]);
    assert_eq!(passes(&mut log), [false, true, false, true]);
    let at = log.property(&["_opening"]);
    log.one_step(vec![Operation::RemoveProperty { at }]);
    assert_eq!(passes(&mut log), [true, true, false, true]);
}

// --- "A formula moved out of its Table keeps the cell it read, or `#REF!`
// when there was none" ---

#[test]
fn r241_a_formula_cut_out_of_its_table_keeps_the_cell_it_read() {
    let mut log = Log::plain();
    for row in 0..4 {
        let at = log.cell(BALANCE, row);
        log.page.apply(vec![Operation::SetFormula {
            at,
            text: "=PREVIOUS([@Amount])+NEXT([@Amount])".into(),
        }]);
    }
    let cut = log.cut((1, 1), (2, 2), log.sums, (4, 4));
    log.one_step(vec![cut]);
    let at = log.page.cell(log.sums, 4, 4);
    let header = log.shown(&at) == "Balance";
    let at = log.page.cell(log.sums, 4 + u32::from(header), 4);
    assert_eq!(log.text(&at), "=Log[Amount][1]+Log[Amount][3]");
    assert_eq!(log.shown(&at), "4");
    // The first row has nothing above it, the last nothing below.
    let cut = log.cut((0, 0), (2, 2), log.sums, (8, 4));
    log.one_step(vec![cut]);
    let at = log.page.cell(log.sums, 8 + u32::from(header), 4);
    assert_eq!(log.shown(&at), "#REF!");
    assert_eq!(log.text(&at), "=#REF!+Log[Amount][2]");
    let cut = log.cut((3, 3), (2, 2), log.sums, (12, 4));
    log.one_step(vec![cut]);
    let at = log.page.cell(log.sums, 12 + u32::from(header), 4);
    assert_eq!(log.text(&at), "=Log[Amount][3]+#REF!");
}

#[test]
fn r241_a_formula_cut_with_the_cell_it_reads_follows_it() {
    let mut log = Log::plain();
    let at = log.cell(BALANCE, 1);
    log.page.apply(vec![Operation::SetFormula {
        at,
        text: "=PREVIOUS([@Amount])*2".into(),
    }]);
    let cut = log.cut((0, 1), (1, 2), log.sums, (4, 0));
    log.one_step(vec![cut]);
    let header = u32::from(log.shown(&log.page.cell(log.sums, 4, 0)) == "Amount");
    let at = log.page.cell(log.sums, 5 + header, 1);
    assert_eq!(log.text(&at), format!("=A{}*2", 5 + header));
    assert_eq!(log.shown(&at), "2");
}

#[test]
fn r241_a_formula_cut_from_the_first_row_keeps_the_opening_entry_it_read() {
    let mut log = Log::plain();
    log.opening(&[("f1", 1000.0)]);
    let at = log.cell(BALANCE, 0);
    log.page.apply(vec![Operation::SetFormula {
        at,
        text: "=PREVIOUS([@Amount])+1".into(),
    }]);
    let cut = log.cut((0, 0), (2, 2), log.sums, (4, 4));
    log.one_step(vec![cut]);
    let header = u32::from(log.shown(&log.page.cell(log.sums, 4, 4)) == "Balance");
    let at = log.page.cell(log.sums, 4 + header, 4);
    assert_eq!(log.text(&at), "=Log._opening.f1+1");
    assert_eq!(log.shown(&at), "1001");
}

#[test]
fn r241_a_formula_moved_inside_its_table_reads_its_new_neighbour() {
    let mut log = Log::plain();
    let at = log.cell(BALANCE, 1);
    log.page.apply(vec![Operation::SetFormula {
        at,
        text: "=PREVIOUS([@Amount])".into(),
    }]);
    let cut = log.cut((1, 1), (2, 2), log.log, (3, 2));
    log.one_step(vec![cut]);
    assert_eq!(log.balances(), ["", "", "", "3"]);
}

// --- "The tidy text is `PREVIOUS([@Field])` and `PREVIOUS([@Field], 12)`";
// kept by field ---

#[test]
fn r241_the_text_is_tidy_and_follows_a_renamed_field() {
    let mut log = Log::plain();
    let first = log.cell(BALANCE, 0);
    for (typed, tidy) in [
        ("=previous( [@[Amount]] , 1 )", "=PREVIOUS([@Amount])"),
        ("=PREVIOUS([@Amount],12)", "=PREVIOUS([@Amount], 12)"),
        ("=Next([@amount],02)*2", "=NEXT([@Amount], 2)*2"),
        ("=PREVIOUS([@Balance])+[@Amount]", RUNNING),
    ] {
        log.formula(typed);
        assert_eq!(log.text(&first), tidy);
        // The tidy text reads back to itself.
        log.formula(tidy);
        assert_eq!(log.text(&first), tidy);
    }
    let table = log.table.clone();
    log.one_step(vec![Operation::RenameField {
        table: table.clone(),
        field: BALANCE,
        name: "Left over".into(),
    }]);
    assert_eq!(log.text(&first), "=PREVIOUS([@Left over])+[@Amount]");
}

#[test]
fn r241_a_deleted_field_reads_ref_until_undone() {
    let mut log = Log::new("=PREVIOUS([@Amount])");
    log.opening(&[("f1", 5.0)]);
    let table = log.table.clone();
    log.one_step(vec![Operation::DeleteFields {
        table,
        fields: vec![AMOUNT],
    }]);
    // Every row, the first and its opening entry included.
    assert_eq!(log.balances(), ["#REF!"; 4]);
    let first = log.cell(BALANCE, 0);
    assert_eq!(log.text(&first), "=#REF!");
}

#[test]
fn r241_a_saved_table_opens_with_its_neighbours_and_opening_row() {
    let mut log = Log::new(RUNNING);
    log.opening(&[("f2", 100.0)]);
    let functions = crate::shapes::shaped();
    let saved = save(log.page.engine.document_mut(), &functions, false, &KeptFile::default()).bytes;
    let (mut doc, _, _) = open(&saved, &functions).unwrap();
    doc.recalc(&functions);
    *log.page.engine.document_mut() = doc;
    assert_eq!(log.balances(), ["101", "103", "106", "110"]);
    let at = log.property(&["_opening", "f2"]);
    log.one_step(vec![Operation::SetValue {
        at,
        value: Value::number(200.0),
    }]);
    assert_eq!(log.balances(), ["201", "203", "206", "210"]);
}

/// What an older engine let into a file still opens: a same-row field in a
/// property read `#REF!`, and the two words were functions there never were.
#[test]
fn r241_a_file_with_what_older_rules_took_still_opens() {
    let mut log = Log::plain();
    let functions = crate::shapes::shaped();
    let doc = log.page.engine.document_mut();
    let table = log.table.clone();
    let old = [
        doc.compile_saved("=[@Amount]", &table, &functions).unwrap(),
        doc.compile_saved("=PREVIOUS(5)", &table, &functions).unwrap(),
    ];
    for (name, formula) in ["one", "two"].into_iter().zip(old) {
        doc.set_property(log.log, name, Slot::from(formula)).unwrap();
    }
    let saved = save(doc, &functions, false, &KeptFile::default()).bytes;
    let (mut doc, _, _) = open(&saved, &functions).unwrap();
    doc.recalc(&functions);
    *log.page.engine.document_mut() = doc;
    let (one, two) = (log.property(&["one"]), log.property(&["two"]));
    assert_eq!(log.shown(&one), "#REF!");
    assert_eq!(log.shown(&two), "#NAME?");
}

// --- R242: "The place one above the first row, as PREVIOUS counts, is the
// field's entry there, or Empty when there is none" ---

#[test]
fn r242_the_opening_row_is_the_place_above_the_first() {
    let mut log = Log::new(RUNNING);
    log.opening(&[("f2", 1000.0)]);
    assert_eq!(log.balances(), ["1001", "1003", "1006", "1010"]);
    let at = log.property(&["_opening", "f2"]);
    log.one_step(vec![Operation::SetValue {
        at: at.clone(),
        value: Value::number(2000.0),
    }]);
    assert_eq!(log.balances(), ["2001", "2003", "2006", "2010"]);
    // Without its entry, and without the row, Empty.
    log.one_step(vec![Operation::RemoveProperty { at }]);
    assert_eq!(log.balances(), ["1", "3", "6", "10"]);
    log.opening(&[("f2", 7.0)]);
    assert_eq!(log.balances()[0], "8");
    let at = log.property(&["_opening"]);
    log.one_step(vec![Operation::RemoveProperty { at }]);
    assert_eq!(log.balances(), ["1", "3", "6", "10"]);
}

#[test]
fn r242_any_distance_that_lands_there_reads_it_and_further_up_is_empty() {
    let mut log = Log::new("=PREVIOUS([@Amount], 3)");
    log.opening(&[("f1", 1000.0)]);
    assert_eq!(log.balances(), ["", "", "1000", "1"]);
    // NEXT never reads it.
    log.formula("=NEXT([@Amount])");
    assert_eq!(log.balances(), ["2", "3", "4", ""]);
}

// --- "It is not one of the Table's rows: it has no position, and sorting,
// filters, ranges and row operations leave it alone" ---

#[test]
fn r242_rows_sorts_and_ranges_leave_it_alone() {
    let mut log = Log::new(RUNNING);
    log.opening(&[("f1", 500.0), ("f2", 1000.0)]);
    let sum = log.page.cell(log.sums, 9, 0);
    log.page.apply(vec![Operation::SetFormula {
        at: sum.clone(),
        text: "=SUM(Log[Amount])".into(),
    }]);
    assert_eq!(log.shown(&sum), "10");
    let insert = log.insert(0, 100.0);
    log.one_step(vec![insert]);
    assert_eq!(log.balances(), ["1100", "1101", "1103", "1106", "1110"]);
    let table = log.table.clone();
    log.one_step(vec![Operation::SortRows {
        table: table.clone(),
        field: AMOUNT,
        descending: false,
    }]);
    assert_eq!(log.balances(), ["1001", "1003", "1006", "1010", "1110"]);
    log.one_step(vec![Operation::DeleteRows { table, at: 0, count: 5 }]);
    let insert = log.insert(0, 1.0);
    log.one_step(vec![insert]);
    assert_eq!(log.balances(), ["1001"]);
    let entry = log.property(&["_opening", "f1"]);
    assert_eq!(log.shown(&entry), "500");
}

// --- "An entry holds a value or a formula of its own, also in a calculated
// field" ---

#[test]
fn r242_an_entry_holds_a_value_or_a_formula_of_its_own() {
    let mut log = Log::new(RUNNING);
    log.opening(&[("f2", 1000.0)]);
    let at = log.property(&["_opening", "f2"]);
    log.one_step(vec![Operation::SetFormula {
        at,
        text: "=Sums!A2".into(),
    }]);
    assert_eq!(log.balances(), ["71", "73", "76", "80"]);
    let a1 = log.page.cell(log.sums, 0, 0);
    log.one_step(vec![Operation::SetValue {
        at: a1,
        value: Value::number(1.0),
    }]);
    assert_eq!(log.balances(), ["11", "13", "16", "20"]);
}

#[test]
fn r242_an_entry_cant_read_a_row_and_is_refused_with_outside_table() {
    let mut log = Log::new(RUNNING);
    log.opening(&[("f2", 1000.0)]);
    let (whole, entry) = (log.property(&["_opening"]), log.property(&["_opening", "f2"]));
    for text in [
        "=[@Amount]",
        "=[@Amount]*2",
        "=PREVIOUS([@Balance])",
        "=NEXT([@Balance])",
    ] {
        let set = Operation::SetFormula {
            at: entry.clone(),
            text: text.into(),
        };
        assert_eq!(refused(&mut log.page, vec![set]), EngineError::OutsideTable, "{text}");
        // Nor in the whole row sent at once.
        let mut held = Object::new();
        held.set("f2", super::wire::formula_text(text)).unwrap();
        let put = Operation::SetProperty {
            at: whole.clone(),
            slot: Slot::new(held.into()),
        };
        assert_eq!(refused(&mut log.page, vec![put]), EngineError::OutsideTable, "{text}");
        // The formula bar's preview says the same.
        let asked = log.page.ask(Asked::Evaluate {
            at: entry.clone(),
            text: text.into(),
            overrides: Vec::new(),
        });
        assert!(matches!(asked, Err(EngineError::OutsideTable)), "{text}: {asked:?}");
    }
    // The whole field is there to read.
    log.one_step(vec![Operation::SetFormula {
        at: entry,
        text: "=SUM(this[Amount])".into(),
    }]);
    assert_eq!(log.balances()[0], "11");
}

#[test]
fn r242_a_copied_block_has_an_opening_row_of_its_own_and_a_locked_one_keeps_it() {
    let mut log = Log::new(RUNNING);
    log.opening(&[("f2", 1000.0)]);
    let copy = log.page.apply(vec![Operation::CopyBlock {
        block: log.log,
        name: "Copy".into(),
        layout: Value::Empty,
    }]);
    let [Made::Block(id)] = copy.made[..] else {
        panic!("{:?}", copy.made)
    };
    let mut entry = log.property(&["_opening", "f2"]);
    entry.root = Root::Block(id);
    log.one_step(vec![Operation::SetValue {
        at: entry,
        value: Value::number(5.0),
    }]);
    assert_eq!(log.balances()[0], "1001");
    let mut first = log.cell(BALANCE, 0);
    first.root = Root::Block(id);
    assert_eq!(log.shown(&first), "6");
    let (lock, entry) = (log.property(&["_locked"]), log.property(&["_opening", "f2"]));
    log.page.apply(vec![Operation::SetProperty {
        at: lock,
        slot: Slot::new(Value::boolean(true)),
    }]);
    let set = Operation::SetValue {
        at: entry,
        value: Value::number(5.0),
    };
    assert_eq!(refused(&mut log.page, vec![set]), EngineError::BlockLocked);
}

/// Only the Table that is a block's `data` has one.
#[test]
fn r242_a_table_inside_an_object_has_none() {
    let mut log = Log::plain();
    log.opening(&[("f0", 9.0), ("f1", 9.0)]);
    let at = log.property(&["box"]);
    let mut held = Table::new(&["Day", "Amount", "Balance"]).unwrap();
    held.insert_row(0, row(3.0)).unwrap();
    log.page.apply(vec![Operation::SetProperty {
        at: at.clone(),
        slot: Slot::new(held.into()),
    }]);
    // Such a Table's own row is written with the path to it, and PREVIOUS
    // takes no path.
    let cell = at.then(Step::Field(DAY, 0));
    let set = Operation::SetFormula {
        at: cell,
        text: "=PREVIOUS([@Amount])".into(),
    };
    assert_eq!(refused(&mut log.page, vec![set]), EngineError::OutsideTable);
}

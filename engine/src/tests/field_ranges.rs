//! R235: a range of Table fields, `Sales[Jan:Mar]`. Every case goes through
//! the byte API.

use super::PushRow;
use super::wire::Page;
use crate::table::FieldId;
use crate::*;

pub(super) const JAN: FieldId = FieldId(1);
pub(super) const FEB: FieldId = FieldId(2);
pub(super) const MAR: FieldId = FieldId(3);
pub(super) const TOTAL: FieldId = FieldId(4);

/// Sales (Item, Jan, Feb, Mar, Total: Pen 1 2 3 6, Pad 10 20 30 60, Ink 100
/// 200 300 600) and a Grid, Calc, whose A1 holds the formula under test.
pub(super) struct Example {
    pub(super) page: Page,
    pub(super) table: Address,
    pub(super) a1: Address,
}

pub(super) fn example_with(mut page: Page) -> Example {
    let mut table = Table::new(&["Item", "Jan", "Feb", "Mar", "Total"]).unwrap();
    for (item, n) in [("Pen", 1.0), ("Pad", 10.0), ("Ink", 100.0)] {
        table
            .push_row(vec![
                Slot::new(Value::text(item)),
                Slot::new(Value::number(n)),
                Slot::new(Value::number(2.0 * n)),
                Slot::new(Value::number(3.0 * n)),
                Slot::new(Value::number(6.0 * n)),
            ])
            .unwrap();
    }
    let new = BlockId::made_by(0);
    let data = page.engine.document_mut().keys.intern("data");
    let changes = page.apply(vec![
        Operation::AddBlock,
        Operation::SetProperty {
            at: Address::block(new).then(Step::Key(data)),
            slot: Slot::new(table.into()),
        },
        Operation::RenameBlock {
            block: new,
            name: "Sales".into(),
        },
    ]);
    let Made::Block(sales) = changes.made[0] else { panic!() };
    let calc = page.grid("Calc", &[]);
    let a1 = page.cell(calc, 0, 0);
    Example {
        page,
        table: Address::block(sales).then(Step::Key(data)),
        a1,
    }
}

pub(super) fn example() -> Example {
    example_with(Page::new())
}

impl Example {
    pub(super) fn apply(&mut self, operation: Operation) -> Changes {
        self.page.apply(vec![operation])
    }

    pub(super) fn enter(&mut self, text: &str) -> Result<(), EngineError> {
        let operation = Operation::SetFormula {
            at: self.a1.clone(),
            text: text.into(),
        };
        match self.page.send(Request::Apply(Transaction::new(vec![operation]))) {
            Reply::Apply(Ok(_)) => Ok(()),
            Reply::Apply(Err(error)) => Err(error),
            other => panic!("{other:?}"),
        }
    }

    pub(super) fn text(&mut self) -> String {
        match self.page.ask(Asked::CellInfo(self.a1.clone())) {
            Ok(Answer::CellInfo(info)) => info.formula.expect("a formula"),
            other => panic!("cell info: {other:?}"),
        }
    }

    pub(super) fn value(&self) -> Value {
        self.page.engine.document().result(&self.a1).expect("a result").value
    }

    pub(super) fn number(&self) -> f64 {
        match self.value() {
            Value::Literal(Literal::Number(n)) => n,
            other => panic!("{other:?}"),
        }
    }

    /// Enters the formula; answers its result and the text it reads back as.
    pub(super) fn sum(&mut self, text: &str) -> (f64, String) {
        self.enter(text).unwrap_or_else(|error| panic!("{text}: {error:?}"));
        (self.number(), self.text())
    }

    pub(super) fn move_field(&mut self, field: FieldId, to: usize) -> Changes {
        let table = self.table.clone();
        self.apply(Operation::MoveField { table, field, to })
    }

    pub(super) fn rename(&mut self, field: FieldId, name: &str) {
        let table = self.table.clone();
        self.apply(Operation::RenameField {
            table,
            field,
            name: name.into(),
        });
    }

    pub(super) fn insert(&mut self, at: usize, name: &str) -> FieldId {
        let table = self.table.clone();
        let changes = self.apply(Operation::InsertField {
            table,
            at,
            name: name.into(),
        });
        let Made::Field(field) = changes.made[0] else { panic!() };
        field
    }

    pub(super) fn delete(&mut self, field: FieldId) -> Changes {
        let table = self.table.clone();
        self.apply(Operation::DeleteFields {
            table,
            fields: vec![field],
        })
    }

    pub(super) fn undo(&mut self, changes: &Changes) {
        assert!(matches!(
            self.page.send(Request::Undo(changes.record.clone())),
            Reply::Undo(Ok(_))
        ));
    }
}

#[test]
fn r235_a_range_of_fields_reads_every_row_of_the_fields_between_its_ends() {
    let mut e = example();
    assert_eq!(
        e.sum("=TESTSUM(Sales[Jan:Mar])"),
        (666.0, "=TESTSUM(Sales[Jan:Mar])".into())
    );
    assert_eq!(
        e.sum("=TESTSUM(Sales[Feb:Total])"),
        (1221.0, "=TESTSUM(Sales[Feb:Total])".into())
    );
    // Names are found without case and written as the Table has them.
    assert_eq!(
        e.sum("=TESTSUM(sales[jan:FEB])"),
        (333.0, "=TESTSUM(Sales[Jan:Feb])".into())
    );
    // Its value is a rectangle: rows by fields.
    e.enter("=Sales[Jan:Feb]").unwrap();
    match e.value() {
        Value::Array(array) => {
            assert_eq!((array.rows(), array.columns()), (3, 2));
            let cell = |row, column| array.get(row, column).and_then(Slot::value).cloned();
            assert!(matches!(cell(1, 0), Some(Value::Literal(Literal::Number(n))) if n == 10.0));
            assert!(matches!(cell(2, 1), Some(Value::Literal(Literal::Number(n))) if n == 200.0));
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn r235_rows_follow_a_range_of_fields() {
    let mut e = example();
    assert_eq!(
        e.sum("=TESTSUM(Sales[Jan:Mar][2])"),
        (60.0, "=TESTSUM(Sales[Jan:Mar][2])".into())
    );
    assert_eq!(
        e.sum("=TESTSUM(Sales[Jan:Mar][2:3])"),
        (660.0, "=TESTSUM(Sales[Jan:Mar][2:3])".into())
    );
    assert_eq!(
        e.sum("=TESTSUM(Sales[Jan:Mar][3:2])"),
        (660.0, "=TESTSUM(Sales[Jan:Mar][2:3])".into())
    );
    // A row the Table doesn't have reads #REF!, as one field's does.
    e.enter("=TESTSUM(Sales[Jan:Mar][9])").unwrap();
    assert_eq!(e.value().error_kind(), Some(ErrorKind::Ref));
    // No step may follow the rows.
    assert_eq!(e.enter("=Sales[Jan:Mar][2][1]"), Err(EngineError::InvalidFormula));
}

#[test]
fn r235_the_ends_are_written_leftmost_first_and_one_field_is_a_field() {
    let mut e = example();
    assert_eq!(
        e.sum("=TESTSUM(Sales[Mar:Jan])"),
        (666.0, "=TESTSUM(Sales[Jan:Mar])".into())
    );
    assert_eq!(
        e.sum("=TESTSUM(Sales[Feb:Feb])"),
        (222.0, "=TESTSUM(Sales[Feb])".into())
    );
    assert_eq!(e.sum("=Sales[Feb:Feb][2]"), (20.0, "=Sales[Feb][2]".into()));
    for text in [
        "=Sales[Jan:Nope]",
        "=Sales[Nope:Mar]",
        "=Sales[Jan:]",
        "=Sales[:Mar]",
        "=Sales[Jan:Feb:Mar]",
    ] {
        assert_eq!(e.enter(text), Err(EngineError::MissingField), "{text}");
    }
}

#[test]
fn r235_a_name_with_a_colon_is_still_one_field_and_quoted_as_an_end() {
    let mut e = example();
    let ratio = e.insert(5, "Ratio 1:2");
    let table = e.table.clone();
    e.apply(Operation::SetValue {
        at: table.clone().then(Step::Field(ratio, 0)),
        value: Value::number(0.5),
    });
    // R143 stands: the whole text is a field of the Table.
    assert_eq!(
        e.sum("=TESTSUM(Sales[Ratio 1:2])"),
        (0.5, "=TESTSUM(Sales[Ratio 1:2])".into())
    );
    // As an end it is quoted, and the text is written with both ends quoted.
    let written = "=TESTSUM(Sales['Total':'Ratio 1:2'])";
    for text in [
        "=TESTSUM(Sales['Total':'Ratio 1:2'])",
        "=TESTSUM(Sales['Ratio 1:2':Total])",
        "=TESTSUM(Sales[Total:'Ratio 1:2'])",
        "=TESTSUM(Sales[Total:Ratio 1:2])",
    ] {
        assert_eq!(e.sum(text), (666.5, written.into()), "{text}");
    }
    // A field named like a whole range is read first; the range that was
    // there is then written in quotes, so its text still reads back as it.
    assert_eq!(e.sum("=TESTSUM(Sales[Jan:Mar])").0, 666.0);
    e.rename(ratio, "Jan:Mar");
    assert_eq!(e.text(), "=TESTSUM(Sales['Jan':'Mar'])");
    assert_eq!(
        e.sum("=TESTSUM(Sales['Jan':'Mar'])"),
        (666.0, "=TESTSUM(Sales['Jan':'Mar'])".into())
    );
    assert_eq!(
        e.sum("=TESTSUM(Sales[Jan:Mar])"),
        (0.5, "=TESTSUM(Sales[Jan:Mar])".into())
    );
}

#[test]
fn r235_a_renamed_field_shows_its_new_name() {
    let mut e = example();
    e.sum("=TESTSUM(Sales[Jan:Mar])");
    e.rename(FEB, "February");
    assert_eq!((e.number(), e.text()), (666.0, "=TESTSUM(Sales[Jan:Mar])".into()));
    e.rename(JAN, "January");
    assert_eq!((e.number(), e.text()), (666.0, "=TESTSUM(Sales[January:Mar])".into()));
}

#[test]
fn r235_a_field_inserted_or_moved_between_the_ends_joins_and_one_moved_out_leaves() {
    let mut e = example();
    e.sum("=TESTSUM(Sales[Jan:Mar])");
    // Inserted between Jan and Feb: it joins, and its cells are heard.
    let extra = e.insert(2, "Extra");
    assert_eq!(e.number(), 666.0);
    let table = e.table.clone();
    e.apply(Operation::SetValue {
        at: table.then(Step::Field(extra, 1)),
        value: Value::number(1000.0),
    });
    assert_eq!((e.number(), e.text()), (1666.0, "=TESTSUM(Sales[Jan:Mar])".into()));
    // Total moved between the ends joins.
    let moved = e.move_field(TOTAL, 2);
    assert_eq!(e.number(), 2332.0);
    e.undo(&moved);
    assert_eq!(e.number(), 1666.0);
    // Extra moved out leaves.
    e.move_field(extra, 0);
    assert_eq!(e.number(), 666.0);
    // An end moved past the other: the range is still what stands between
    // them, and the text is written leftmost first.
    e.move_field(MAR, 1);
    assert_eq!((e.number(), e.text()), (444.0, "=TESTSUM(Sales[Mar:Jan])".into()));
}

#[test]
fn r235_a_deleted_middle_field_leaves_and_a_deleted_end_is_ref_until_undo() {
    let mut e = example();
    e.sum("=TESTSUM(Sales[Jan:Mar])");
    let middle = e.delete(FEB);
    assert_eq!((e.number(), e.text()), (444.0, "=TESTSUM(Sales[Jan:Mar])".into()));
    e.undo(&middle);
    assert_eq!(e.number(), 666.0);
    let end = e.delete(MAR);
    assert_eq!(e.value().error_kind(), Some(ErrorKind::Ref));
    assert_eq!(e.text(), "=TESTSUM(#REF!)");
    e.undo(&end);
    assert_eq!((e.number(), e.text()), (666.0, "=TESTSUM(Sales[Jan:Mar])".into()));
}

#[test]
fn r235_an_edit_in_a_covered_cell_recalculates_and_one_outside_the_rows_does_not_change_it() {
    let mut e = example();
    e.sum("=TESTSUM(Sales[Jan:Mar][2:3])");
    let table = e.table.clone();
    e.apply(Operation::SetValue {
        at: table.clone().then(Step::Field(FEB, 2)),
        value: Value::number(0.0),
    });
    assert_eq!(e.number(), 460.0);
    e.apply(Operation::SetValue {
        at: table.then(Step::Field(FEB, 0)),
        value: Value::number(999.0),
    });
    assert_eq!(e.number(), 460.0);
}

#[test]
fn r235_functions_see_a_rectangle() {
    let mut e = example_with(Page::with_functions(crate::shapes::shaped()));
    for (text, expected) in [
        ("=SUM(Sales[Jan:Mar])", 666.0),
        ("=ROWS(Sales[Jan:Mar])", 3.0),
        ("=COLUMNS(Sales[Jan:Mar])", 3.0),
        ("=COLUMNS(Sales[Jan:Total][2])", 4.0),
        ("=ROWS(Sales[Jan:Total][2:3])", 2.0),
        ("=SUM(COLUMN(Sales[Feb:Mar]))", 7.0),
        ("=INDEX(Sales[Jan:Mar],2,3)", 30.0),
        ("=SUM(INDEX(Sales[Jan:Mar],3,0))", 600.0),
        ("=VLOOKUP(10,Sales[Jan:Total],4,FALSE)", 60.0),
        ("=MAX(Sales[Jan:Mar][1])", 3.0),
        ("=COUNT(Sales[Item:Total])", 12.0),
        ("=COUNTA(Sales[Item:Total])", 15.0),
    ] {
        e.enter(text).unwrap_or_else(|error| panic!("{text}: {error:?}"));
        assert!(
            matches!(e.value(), Value::Literal(Literal::Number(n)) if n == expected),
            "{text}: {:?}",
            e.value()
        );
    }
}

/// The example with a Name, Quarter, that holds `Sales[Jan:Mar][2:3]`,
/// and `=TESTSUM(Quarter)` in Calc's A1.
fn named_range() -> Example {
    let mut e = example();
    let reference = Reference {
        target: e.table.clone(),
        range: Some(RangePart::Fields(MAR, JAN, Some((1, 2)))),
        deleted: false,
    };
    e.page.apply(vec![Operation::AddName {
        name: "Quarter".into(),
        content: Named::Reference(reference),
    }]);
    e.enter("=TESTSUM(Quarter)").unwrap();
    e
}

/// For the golden files: a workbook whose Name holds a range of fields.
pub(super) fn named_range_page() -> Page {
    named_range().page
}

#[test]
fn r235_a_name_holds_a_range_of_fields_through_the_wire_and_the_file() {
    let mut e = named_range();
    assert_eq!(e.number(), 660.0);
    // The file keeps it as its two end fields (range part 6).
    let functions = super::recalc::functions();
    let a1 = e.a1.clone();
    let doc = e.page.engine.document_mut();
    doc.recalc(&functions);
    let saved = crate::file::save(doc, &functions, false, &crate::file::KeptFile::default());
    let (mut back, _, _) = crate::file::open(&saved.bytes, &functions).unwrap();
    back.recalc(&functions);
    assert!(matches!(
        back.result(&a1).map(|r| r.value),
        Ok(Value::Literal(Literal::Number(n))) if n == 660.0
    ));
    let again = crate::file::save(&back, &functions, false, &crate::file::KeptFile::default());
    assert_eq!(again.bytes, saved.bytes);
}

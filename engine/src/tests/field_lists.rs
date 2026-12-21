//! R236: a list of Table fields, `Sales[Jan,Mar]`. Every case goes through
//! the byte API.

use super::field_ranges::{Example, FEB, JAN, MAR, TOTAL, example, example_with};
use super::wire::Page;
use crate::shared::Shared;
use crate::*;

fn cell(value: &Value, row: usize, column: usize) -> f64 {
    let Value::Array(array) = value else {
        panic!("{value:?}")
    };
    match array.get(row, column).and_then(Slot::value) {
        Some(Value::Literal(Literal::Number(n))) => *n,
        other => panic!("{other:?}"),
    }
}

#[test]
fn r236_a_list_of_fields_reads_them_side_by_side_in_the_written_order() {
    let mut e = example();
    assert_eq!(
        e.sum("=TESTSUM(Sales[Jan,Mar])"),
        (444.0, "=TESTSUM(Sales[Jan,Mar])".into())
    );
    // Spaces around a name are no part of it, and names are found without
    // case and written as the Table has them.
    assert_eq!(
        e.sum("=TESTSUM(sales[total, JAN])"),
        (777.0, "=TESTSUM(Sales[Total,Jan])".into())
    );
    // The written order is kept: Mar first.
    e.enter("=Sales[Mar,Jan]").unwrap();
    assert_eq!(e.text(), "=Sales[Mar,Jan]");
    let value = e.value();
    let Value::Array(array) = &value else {
        panic!("{value:?}")
    };
    assert_eq!((array.rows(), array.columns()), (3, 2));
    assert_eq!((cell(&value, 0, 0), cell(&value, 0, 1)), (3.0, 1.0));
    assert_eq!((cell(&value, 2, 0), cell(&value, 2, 1)), (300.0, 100.0));
    // A field may be listed twice.
    assert_eq!(e.sum("=TESTSUM(Sales[Jan,Jan])").0, 222.0);
    // Every piece must be a field.
    assert_eq!(e.enter("=TESTSUM(Sales[Jan,Nope])"), Err(EngineError::MissingField));
    assert_eq!(e.enter("=TESTSUM(Sales[Jan,])"), Err(EngineError::MissingField));
}

#[test]
fn r236_a_piece_may_be_a_range_of_fields() {
    let mut e = example();
    assert_eq!(
        e.sum("=TESTSUM(Sales[Jan:Feb,Total])"),
        (999.0, "=TESTSUM(Sales[Jan:Feb,Total])".into())
    );
    // A range piece is written leftmost first; the pieces keep their order.
    assert_eq!(
        e.sum("=TESTSUM(Sales[Total,Feb:Jan])"),
        (999.0, "=TESTSUM(Sales[Total,Jan:Feb])".into())
    );
    e.enter("=Sales[Total,Feb:Jan]").unwrap();
    let value = e.value();
    assert_eq!(
        (cell(&value, 1, 0), cell(&value, 1, 1), cell(&value, 1, 2)),
        (60.0, 10.0, 20.0)
    );
    // One piece is a range or a field, as before.
    assert_eq!(e.sum("=TESTSUM(Sales['Jan':'Feb'])").1, "=TESTSUM(Sales[Jan:Feb])");
}

#[test]
fn r236_rows_follow_a_list_of_fields() {
    let mut e = example();
    assert_eq!(
        e.sum("=TESTSUM(Sales[Jan,Mar][2])"),
        (40.0, "=TESTSUM(Sales[Jan,Mar][2])".into())
    );
    assert_eq!(
        e.sum("=TESTSUM(Sales[Jan,Mar][3:2])"),
        (440.0, "=TESTSUM(Sales[Jan,Mar][2:3])".into())
    );
    e.enter("=TESTSUM(Sales[Jan,Mar][9])").unwrap();
    assert_eq!(e.value().error_kind(), Some(ErrorKind::Ref));
    assert!(e.enter("=Sales[Jan,Mar][2][1]").is_err());
}

#[test]
fn r236_a_name_with_a_comma_is_still_one_field_and_quoted_in_a_list() {
    let mut e = example();
    let net = e.insert(5, "Revenue, net");
    let table = e.table.clone();
    e.apply(Operation::SetValue {
        at: table.then(Step::Field(net, 0)),
        value: Value::number(0.5),
    });
    // R143 stands: the whole text is a field of the Table.
    assert_eq!(
        e.sum("=TESTSUM(Sales[Revenue, net])"),
        (0.5, "=TESTSUM(Sales[Revenue, net])".into())
    );
    // In a list it is quoted, and then every name is written quoted.
    let written = "=TESTSUM(Sales['Revenue, net','Jan'])";
    for text in [
        "=TESTSUM(Sales['Revenue, net','Jan'])",
        "=TESTSUM(Sales['Revenue, net',Jan])",
    ] {
        assert_eq!(e.sum(text), (111.5, written.into()), "{text}");
    }
    assert_eq!(
        e.sum("=TESTSUM(Sales[Jan,'Revenue, net'])"),
        (111.5, "=TESTSUM(Sales['Jan','Revenue, net'])".into())
    );
    assert_eq!(
        e.sum("=TESTSUM(Sales[Jan:Feb,'Revenue, net'])"),
        (333.5, "=TESTSUM(Sales['Jan':'Feb','Revenue, net'])".into())
    );
    // Unquoted, its two halves are not fields.
    assert_eq!(
        e.enter("=TESTSUM(Sales[Revenue, net,Jan])"),
        Err(EngineError::MissingField)
    );
    // A field named like a whole list is read first; the list that was
    // there is then written in quotes, so its text still reads back as it.
    assert_eq!(e.sum("=TESTSUM(Sales[Jan,Mar])").0, 444.0);
    e.rename(net, "Jan,Mar");
    assert_eq!(e.text(), "=TESTSUM(Sales['Jan','Mar'])");
    assert_eq!(
        e.sum("=TESTSUM(Sales['Jan','Mar'])"),
        (444.0, "=TESTSUM(Sales['Jan','Mar'])".into())
    );
    assert_eq!(
        e.sum("=TESTSUM(Sales[Jan,Mar])"),
        (0.5, "=TESTSUM(Sales[Jan,Mar])".into())
    );
    // A name that holds `]` reads in quotes inside a list too.
    e.rename(net, "a]b");
    assert_eq!(
        e.sum("=TESTSUM(Sales[Jan,'a]b'])"),
        (111.5, "=TESTSUM(Sales['Jan','a]b'])".into())
    );
}

#[test]
fn r236_a_listed_field_follows_its_name_and_keeps_its_place_in_the_list() {
    let mut e = example();
    e.sum("=TESTSUM(Sales[Total,Jan:Feb])");
    e.rename(JAN, "January");
    assert_eq!(e.text(), "=TESTSUM(Sales[Total,January:Feb])");
    // Moving Total to the front of the Table changes nothing in the list.
    e.move_field(TOTAL, 0);
    assert_eq!(e.text(), "=TESTSUM(Sales[Total,January:Feb])");
    assert_eq!(e.number(), 999.0);
    // A range piece still follows the Table: Mar moved between its ends
    // joins it.
    e.move_field(MAR, 3);
    assert_eq!(e.text(), "=TESTSUM(Sales[Total,January:Feb])");
    assert_eq!(e.number(), 1332.0);
}

#[test]
fn r236_a_deleted_listed_field_is_ref_until_undo() {
    let mut e = example();
    e.sum("=TESTSUM(Sales[Jan,Mar])");
    let deleted = e.delete(MAR);
    assert_eq!(e.value().error_kind(), Some(ErrorKind::Ref));
    e.undo(&deleted);
    assert_eq!(e.number(), 444.0);
    assert_eq!(e.text(), "=TESTSUM(Sales[Jan,Mar])");
    // A field that isn't listed changes nothing.
    e.delete(FEB);
    assert_eq!(e.number(), 444.0);
}

#[test]
fn r236_an_edit_in_a_listed_cell_recalculates() {
    let mut e = example();
    e.sum("=TESTSUM(Sales[Jan,Mar][2:3])");
    let table = e.table.clone();
    e.apply(Operation::SetValue {
        at: table.clone().then(Step::Field(MAR, 2)),
        value: Value::number(0.0),
    });
    assert_eq!(e.number(), 140.0);
    e.apply(Operation::SetValue {
        at: table.then(Step::Field(FEB, 2)),
        value: Value::number(999.0),
    });
    assert_eq!(e.number(), 140.0);
}

#[test]
fn r236_functions_see_a_rectangle() {
    let mut e = example_with(Page::with_functions(crate::shapes::shaped()));
    for (text, expected) in [
        ("=SUM(Sales[Jan,Mar])", 444.0),
        ("=ROWS(Sales[Jan,Mar])", 3.0),
        ("=COLUMNS(Sales[Jan,Mar])", 2.0),
        ("=COLUMNS(Sales[Jan:Feb,Total][2])", 3.0),
        ("=ROWS(Sales[Jan,Total][2:3])", 2.0),
        ("=SUM(COLUMN(Sales[Mar,Jan]))", 6.0),
        ("=INDEX(COLUMN(Sales[Mar,Jan]),1,1)", 4.0),
        ("=INDEX(Sales[Mar,Jan],2,1)", 30.0),
        ("=SUM(INDEX(Sales[Jan,Mar,Total],3,0))", 1000.0),
        ("=SUM(INDEX(Sales[Jan,Mar,Total],0,2))", 333.0),
        ("=VLOOKUP(10,Sales[Jan,Total],2,FALSE)", 60.0),
        ("=MAX(Sales[Jan,Mar][1])", 3.0),
        ("=COUNT(Sales[Item,Total])", 3.0),
        ("=COUNTA(Sales[Item,Total])", 6.0),
    ] {
        e.enter(text).unwrap_or_else(|error| panic!("{text}: {error:?}"));
        assert!(
            matches!(e.value(), Value::Literal(Literal::Number(n)) if n == expected),
            "{text}: {:?}",
            e.value()
        );
    }
}

#[test]
fn r236_cell_info_answers_the_pieces() {
    let mut e = example();
    e.sum("=TESTSUM(Sales[Total,Mar:Jan][2:3])");
    let info = match e.page.ask(Asked::CellInfo(e.a1.clone())) {
        Ok(Answer::CellInfo(info)) => info,
        other => panic!("cell info: {other:?}"),
    };
    let reference = &info.references[0];
    assert_eq!(reference.pieces, vec![(TOTAL, TOTAL), (JAN, MAR)]);
    let (at, last) = reference.shape.clone().expect("a shape");
    assert_eq!(at.path.last(), Some(&Step::Field(TOTAL, 1)));
    assert_eq!(last, Some(Step::Field(TOTAL, 2)));
}

/// The example with a Name, Picked, that holds `Sales[Total,Mar:Jan][2:3]`,
/// and `=TESTSUM(Picked)` in Calc's A1.
fn named_list() -> Example {
    let mut e = example();
    let reference = Reference {
        target: e.table.clone(),
        range: Some(RangePart::List(
            Shared::new(vec![(TOTAL, TOTAL), (MAR, JAN)]),
            Some((1, 2)),
        )),
        deleted: false,
    };
    e.page.apply(vec![Operation::AddName {
        name: "Picked".into(),
        content: Named::Reference(reference),
    }]);
    e.enter("=TESTSUM(Picked)").unwrap();
    e
}

/// For the golden files: a workbook whose Name holds a list of fields.
pub(super) fn named_list_page() -> Page {
    named_list().page
}

#[test]
fn r236_a_name_holds_a_list_of_fields_through_the_wire_and_the_file() {
    let mut e = named_list();
    assert_eq!(e.number(), 1320.0);
    // The file keeps it as its pieces (range part 7).
    let functions = super::recalc::functions();
    let a1 = e.a1.clone();
    let doc = e.page.engine.document_mut();
    doc.recalc(&functions);
    let saved = crate::file::save(doc, &functions, false, &crate::file::KeptFile::default());
    let (mut back, _, _) = crate::file::open(&saved.bytes, &functions).unwrap();
    back.recalc(&functions);
    assert!(matches!(
        back.result(&a1).map(|r| r.value),
        Ok(Value::Literal(Literal::Number(n))) if n == 1320.0
    ));
    let again = crate::file::save(&back, &functions, false, &crate::file::KeptFile::default());
    assert_eq!(again.bytes, saved.bytes);
}

//! R100–R107: transactions, change records, undo and redo.

use super::PushRow;
use super::fingerprint::fingerprint;
use super::recalc::{Sheet, functions};
use crate::document::DATA;
use crate::*;

fn set(at: &Address, number: f64) -> Operation {
    Operation::SetValue {
        at: at.clone(),
        value: Value::number(number),
    }
}

fn formula(at: &Address, text: &str) -> Operation {
    Operation::SetFormula {
        at: at.clone(),
        text: text.to_string(),
    }
}

fn apply(s: &mut Sheet, operations: Vec<Operation>) -> Result<Applied, EngineError> {
    s.doc.apply(Transaction::new(operations), &s.functions)
}

fn value(s: &mut Sheet, text: &str) -> String {
    let at = s.at(text);
    format!("{:?}", s.doc.result(&at).unwrap().value)
}

/// A key of the sheet block, which may not be there yet.
fn key(s: &mut Sheet, name: &str) -> Address {
    let id = s.doc.keys.intern(name);
    Address::block(s.sheet).then(Step::Key(id))
}

fn number(n: f64) -> String {
    format!("{:?}", Value::number(n))
}

fn message(text: &str) -> Object {
    let mut message = Object::new();
    for (key, value) in [
        ("content", text),
        ("person", "Siffra"),
        ("timestamp", "2026-11-03T05:00:00"),
    ] {
        message.set(key, Slot::new(Value::text(value))).unwrap();
    }
    message
}

/// A sheet with A1 = 1 and B1 = A1*2, calculated.
fn sheet() -> Sheet {
    let mut s = Sheet::new();
    s.put("A1", "1");
    s.put("B1", "=A1*2");
    s.recalc();
    s
}

#[test]
fn r100_operations_apply_in_order() {
    let mut s = sheet();
    let a1 = s.at("A1");
    apply(&mut s, vec![set(&a1, 5.0), set(&a1, 7.0)]).unwrap();
    assert_eq!(value(&mut s, "A1"), number(7.0));
    assert_eq!(value(&mut s, "B1"), number(14.0));
}

#[test]
fn r100_transaction_is_all_or_nothing() {
    let mut s = sheet();
    let before = fingerprint(&mut s.doc);
    let (a1, c1) = (s.at("A1"), s.at("C1"));
    let error = apply(
        &mut s,
        vec![set(&a1, 5.0), formula(&c1, "=Later1+1"), formula(&c1, "=1+")],
    )
    .unwrap_err();
    assert_eq!(error, EngineError::InvalidFormula);
    assert_eq!(fingerprint(&mut s.doc), before);
}

#[test]
fn r100_failed_transaction_answers_the_first_error() {
    let mut s = sheet();
    let a1 = s.at("A1");
    let error = apply(
        &mut s,
        vec![
            set(&a1, 2.0),
            Operation::RemoveBlock { block: BlockId(99) },
            Operation::RemoveSheet { sheet: SheetId(99) },
        ],
    )
    .unwrap_err();
    assert_eq!(error, EngineError::MissingBlock);
    assert_eq!(value(&mut s, "A1"), number(1.0));
}

#[test]
fn r100_failed_line_delete_takes_back_moved_references() {
    let mut s = sheet();
    s.put("C5", "=A3+1");
    s.recalc();
    let before = fingerprint(&mut s.doc);
    let sheet = s.sheet;
    let error = apply(
        &mut s,
        vec![
            Operation::DeleteLines {
                block: sheet,
                axis: Axis::Rows,
                at: 1,
                count: 1,
            },
            Operation::RemoveComment { comment: CommentId(5) },
        ],
    )
    .unwrap_err();
    assert_eq!(error, EngineError::MissingComment);
    assert_eq!(fingerprint(&mut s.doc), before);
}

#[test]
fn r101_changed_list_names_cells_and_recalculated_results() {
    let mut s = sheet();
    let a1 = s.at("A1");
    let applied = apply(&mut s, vec![set(&a1, 3.0)]).unwrap();
    let grid = Address::block(s.sheet).then(Step::Key(s.doc.keys().id(DATA).unwrap()));
    let cells: Vec<(u32, u32)> = applied
        .changed
        .cells
        .iter()
        .filter(|(at, _)| *at == grid)
        .map(|(_, rect)| (rect.rows.0, rect.columns.0))
        .collect();
    assert_eq!(cells, vec![(0, 0), (0, 1)]);
    assert!(applied.changed.blocks.contains(&s.sheet));
    assert!(applied.changed.done);
}

#[test]
fn r101_changed_list_names_property_paths() {
    let mut s = sheet();
    let at = key(&mut s, "note");
    let applied = apply(
        &mut s,
        vec![Operation::SetProperty {
            at: at.clone(),
            slot: Slot::new(Value::text("hi")),
        }],
    )
    .unwrap();
    assert!(applied.changed.properties.contains(&at));
    assert!(applied.changed.cells.is_empty());
}

#[test]
fn r101_record_never_holds_results_they_are_recalculated() {
    let mut s = sheet();
    let a1 = s.at("A1");
    let applied = apply(&mut s, vec![set(&a1, 10.0)]).unwrap();
    assert_eq!(value(&mut s, "B1"), number(20.0));
    assert!(!format!("{:?}", applied.record).contains("20.0"));
    s.doc.undo(&applied.record, &s.functions).unwrap();
    assert_eq!(value(&mut s, "B1"), number(2.0));
}

#[test]
fn r101_follow_on_bindings_are_in_the_record() {
    let mut s = sheet();
    s.put("C1", "=Rates+1");
    s.recalc();
    let before = fingerprint(&mut s.doc);
    let applied = apply(
        &mut s,
        vec![Operation::AddName {
            name: "Rates".into(),
            content: Named::Value(Slot::new(Value::number(4.0))),
        }],
    )
    .unwrap();
    assert_eq!(value(&mut s, "C1"), number(5.0));
    s.doc.undo(&applied.record, &s.functions).unwrap();
    assert!(value(&mut s, "C1").contains("Name"));
    assert_eq!(fingerprint(&mut s.doc), before);
}

#[test]
fn r103_records_are_held_by_the_app_and_undo_in_any_order_that_fits() {
    let mut s = sheet();
    let (a1, c1) = (s.at("A1"), s.at("C1"));
    let first = apply(&mut s, vec![set(&a1, 2.0)]).unwrap().record;
    let second = apply(&mut s, vec![set(&c1, 9.0)]).unwrap().record;
    // The two records touch different cells, so the first fits first.
    s.doc.undo(&first, &s.functions).unwrap();
    s.doc.undo(&second, &s.functions).unwrap();
    assert_eq!(value(&mut s, "A1"), number(1.0));
    assert_eq!(value(&mut s, "C1"), "Empty");
}

#[test]
fn r104_undo_and_redo_restore_the_document_exactly() {
    let mut s = sheet();
    let start = fingerprint(&mut s.doc);
    let (a1, d4) = (s.at("A1"), s.at("D4"));
    let applied = apply(
        &mut s,
        vec![
            set(&a1, 3.0),
            formula(&d4, "=TESTSUM(A1:B1)"),
            Operation::SetStyle {
                at: d4.clone(),
                style: None,
            },
        ],
    )
    .unwrap();
    let after = fingerprint(&mut s.doc);
    s.doc.undo(&applied.record, &s.functions).unwrap();
    assert_eq!(fingerprint(&mut s.doc), start);
    s.doc.redo(&applied.record, &s.functions).unwrap();
    assert_eq!(fingerprint(&mut s.doc), after);
}

#[test]
fn r104_undo_of_a_record_that_does_not_fit_is_refused() {
    let mut s = sheet();
    let a1 = s.at("A1");
    let first = apply(&mut s, vec![set(&a1, 2.0)]).unwrap().record;
    apply(&mut s, vec![set(&a1, 3.0)]).unwrap();
    let before = fingerprint(&mut s.doc);
    assert_eq!(
        s.doc.undo(&first, &s.functions).unwrap_err(),
        EngineError::RecordMismatch
    );
    assert_eq!(fingerprint(&mut s.doc), before);
}

#[test]
fn r104_redo_of_a_record_that_does_not_fit_is_refused() {
    let mut s = sheet();
    let a1 = s.at("A1");
    let record = apply(&mut s, vec![set(&a1, 2.0)]).unwrap().record;
    assert_eq!(
        s.doc.redo(&record, &s.functions).unwrap_err(),
        EngineError::RecordMismatch
    );
}

#[test]
fn r104_refused_undo_changes_nothing_even_halfway() {
    let mut s = sheet();
    let (a1, c1) = (s.at("A1"), s.at("C1"));
    let record = apply(&mut s, vec![set(&a1, 2.0), set(&c1, 5.0)]).unwrap().record;
    // A1 no longer holds what the record ends on; C1 still does, and is
    // undone first, then put back.
    apply(&mut s, vec![set(&a1, 8.0)]).unwrap();
    let before = fingerprint(&mut s.doc);
    assert_eq!(
        s.doc.undo(&record, &s.functions).unwrap_err(),
        EngineError::RecordMismatch
    );
    assert_eq!(fingerprint(&mut s.doc), before);
}

#[test]
fn r105_undo_of_a_remove_brings_back_the_same_ids() {
    let mut s = sheet();
    let anchor = s.at("A1");
    let made = apply(
        &mut s,
        vec![Operation::AddComment {
            anchor: anchor.clone(),
            message: message("check"),
        }],
    )
    .unwrap()
    .made;
    let [Made::Comment(comment)] = made[..] else {
        panic!("{made:?}")
    };
    let start = fingerprint(&mut s.doc);
    let sheet = s.sheet;
    let removed = apply(
        &mut s,
        vec![
            Operation::RemoveComment { comment },
            Operation::RemoveBlock { block: sheet },
        ],
    )
    .unwrap();
    assert!(s.doc.block(sheet).is_none());
    s.doc.undo(&removed.record, &s.functions).unwrap();
    assert!(s.doc.block(sheet).is_some());
    assert!(s.doc.comment(comment).is_some());
    assert_eq!(fingerprint(&mut s.doc), start);
}

#[test]
fn r105_undo_of_a_removed_key_puts_it_back_in_its_place_and_spelling() {
    let mut s = sheet();
    let first = key(&mut s, "First");
    let second = key(&mut s, "second");
    for at in [&first, &second] {
        apply(
            &mut s,
            vec![Operation::SetProperty {
                at: at.clone(),
                slot: Slot::new(Value::number(1.0)),
            }],
        )
        .unwrap();
    }
    let keys = |s: &Sheet| -> Vec<String> {
        s.doc
            .block(s.sheet)
            .unwrap()
            .object()
            .keys()
            .map(String::from)
            .collect()
    };
    let start = keys(&s);
    let record = apply(&mut s, vec![Operation::RemoveProperty { at: first }])
        .unwrap()
        .record;
    s.doc.undo(&record, &s.functions).unwrap();
    assert_eq!(keys(&s), start);
}

#[test]
fn r105_undo_of_an_add_frees_no_id() {
    let mut s = sheet();
    let first = apply(&mut s, vec![Operation::AddBlock]).unwrap();
    s.doc.undo(&first.record, &s.functions).unwrap();
    let second = apply(&mut s, vec![Operation::AddBlock]).unwrap();
    assert_ne!(first.made, second.made);
}

#[test]
fn r105_undo_of_an_added_look_withdraws_it_and_redo_brings_its_id_back() {
    let mut s = sheet();
    let mut fill = Object::new();
    fill.set("color", Slot::new(Value::text("red"))).unwrap();
    let look = LookParts {
        fill: Some(fill),
        ..LookParts::default()
    };
    let a1 = s.at("A1");
    let applied = apply(&mut s, vec![Operation::AddStyle { look }]).unwrap();
    let [Made::Style(id)] = applied.made[..] else { panic!() };
    s.doc.undo(&applied.record, &s.functions).unwrap();
    assert!(!s.doc.styles().contains(id));
    let refused = apply(
        &mut s,
        vec![Operation::SetStyle {
            at: a1,
            style: Some(id),
        }],
    );
    assert_eq!(refused.unwrap_err(), EngineError::MissingStyle);
    s.doc.redo(&applied.record, &s.functions).unwrap();
    assert!(s.doc.styles().contains(id));
}

#[test]
fn r106_settings_are_not_operations() {
    let names: Vec<&str> = CommandKind::ALL.iter().map(|kind| kind.model_name()).collect();
    assert!(names.contains(&"set_budget") && names.contains(&"recalc_volatile"));
    let a1 = Address::block(BlockId(0));
    let operation = Operation::SetValue {
        at: a1,
        value: Value::Empty,
    };
    assert!(!matches!(
        operation.kind(),
        CommandKind::SetBudget | CommandKind::RecalcVolatile | CommandKind::Apply
    ));
}

#[test]
fn r42_undo_of_a_line_delete_restores_cells_and_references() {
    let mut s = sheet();
    s.put("A3", "5");
    s.put("C5", "=A3+1");
    s.put("D5", "=TESTSUM(A2:A4)");
    s.put("E5", "=TESTSUM(A3:A6)");
    s.recalc();
    let start = fingerprint(&mut s.doc);
    let sheet = s.sheet;
    let applied = apply(
        &mut s,
        vec![Operation::DeleteLines {
            block: sheet,
            axis: Axis::Rows,
            at: 2,
            count: 2,
        }],
    )
    .unwrap();
    let after = fingerprint(&mut s.doc);
    s.doc.undo(&applied.record, &s.functions).unwrap();
    assert_eq!(fingerprint(&mut s.doc), start);
    s.doc.redo(&applied.record, &s.functions).unwrap();
    assert_eq!(fingerprint(&mut s.doc), after);
}

#[test]
fn r42_undo_of_a_line_insert_refuses_when_the_new_lines_were_filled() {
    let mut s = sheet();
    let sheet = s.sheet;
    let applied = apply(
        &mut s,
        vec![Operation::InsertLines {
            block: sheet,
            axis: Axis::Columns,
            at: 0,
            count: 1,
        }],
    )
    .unwrap();
    s.put("A1", "4");
    assert_eq!(
        s.doc.undo(&applied.record, &s.functions).unwrap_err(),
        EngineError::RecordMismatch
    );
}

#[test]
fn r55_copied_cells_move_relative_references_like_excel() {
    let mut s = sheet();
    s.put("B2", "=A2+$A$1");
    let sheet = s.sheet;
    apply(
        &mut s,
        vec![Operation::CopyCells {
            from: sheet,
            rows: (1, 1),
            columns: (1, 1),
            to: sheet,
            at: (3, 2),
        }],
    )
    .unwrap();
    let at = s.at("C4");
    let copied = s.doc.formula_at(&at).unwrap();
    assert_eq!(s.doc.formula_text(&copied, &at, &s.functions).unwrap(), "=B4+$A$1");
}

#[test]
fn r73_undo_of_table_row_changes_restores_the_table() {
    let mut s = sheet();
    let at = key(&mut s, "orders");
    let mut table = Table::new(&["Name", "Qty"]).unwrap();
    for (name, qty) in [("b", 2.0), ("a", 1.0)] {
        table
            .push_row(vec![Slot::new(Value::text(name)), Slot::new(Value::number(qty))])
            .unwrap();
    }
    apply(
        &mut s,
        vec![Operation::SetProperty {
            at: at.clone(),
            slot: Slot::new(table.into()),
        }],
    )
    .unwrap();
    let start = fingerprint(&mut s.doc);
    let applied = apply(
        &mut s,
        vec![
            Operation::SortRows {
                table: at.clone(),
                field: FieldId(0),
                descending: false,
            },
            Operation::InsertRows {
                table: at.clone(),
                at: 1,
                rows: vec![vec![Slot::new(Value::text("c")), Slot::empty()]],
            },
            Operation::DeleteRows {
                table: at.clone(),
                at: 0,
                count: 1,
            },
            Operation::ReorderRows {
                table: at,
                order: vec![1, 0],
            },
        ],
    )
    .unwrap();
    s.doc.undo(&applied.record, &s.functions).unwrap();
    assert_eq!(fingerprint(&mut s.doc), start);
}

#[test]
fn r10_undo_of_sheet_changes_restores_their_order() {
    let mut s = sheet();
    for name in ["One", "Two"] {
        apply(&mut s, vec![Operation::AddSheet { name: name.into() }]).unwrap();
    }
    let start = fingerprint(&mut s.doc);
    let first = s.doc.sheets()[0].id;
    let applied = apply(
        &mut s,
        vec![
            Operation::RenameSheet {
                sheet: first,
                name: "Uno".into(),
            },
            Operation::RemoveSheet { sheet: first },
        ],
    )
    .unwrap();
    s.doc.undo(&applied.record, &s.functions).unwrap();
    assert_eq!(fingerprint(&mut s.doc), start);
    assert_eq!(&*s.doc.sheets()[0].name, "One");
}

#[test]
fn r12_undo_of_swapped_block_names_restores_them() {
    let mut s = sheet();
    let other = apply(&mut s, vec![Operation::AddBlock]).unwrap().made;
    let [Made::Block(other)] = other[..] else { panic!() };
    let sheet = s.sheet;
    apply(
        &mut s,
        vec![Operation::RenameBlock {
            block: other,
            name: "Other".into(),
        }],
    )
    .unwrap();
    let start = fingerprint(&mut s.doc);
    let rename = |block, name: &str| Operation::RenameBlock {
        block,
        name: name.into(),
    };
    let applied = apply(
        &mut s,
        vec![rename(sheet, "Swap"), rename(other, "Sheet"), rename(sheet, "Other")],
    )
    .unwrap();
    s.doc.undo(&applied.record, &s.functions).unwrap();
    assert_eq!(fingerprint(&mut s.doc), start);
    let _ = functions();
}

/// The same document calculated from nothing.
fn rebuilt(s: &mut Sheet) -> String {
    let mut copy = s.doc.clone();
    copy.invalidate();
    copy.recalc(&s.functions);
    fingerprint(&mut copy)
}

#[test]
fn r80_readers_of_a_named_item_follow_its_content_and_its_removal() {
    let mut s = sheet();
    let (a1, c1) = (s.at("A1"), s.at("C1"));
    let made = apply(
        &mut s,
        vec![Operation::AddName {
            name: "Rates".into(),
            content: Named::Reference(Reference {
                target: a1.clone(),
                range: None,
                deleted: false,
            }),
        }],
    )
    .unwrap()
    .made;
    let [Made::Name(rates)] = made[..] else { panic!() };
    apply(&mut s, vec![formula(&c1, "=Rates+1")]).unwrap();
    assert_eq!(value(&mut s, "C1"), number(2.0));
    let start = fingerprint(&mut s.doc);
    let change = apply(
        &mut s,
        vec![Operation::ChangeName {
            name: rates,
            content: Named::Value(Slot::new(Value::number(8.0))),
        }],
    )
    .unwrap();
    assert_eq!(value(&mut s, "C1"), number(9.0));
    apply(&mut s, vec![set(&a1, 5.0)]).unwrap();
    assert_eq!(value(&mut s, "C1"), number(9.0));
    assert_eq!(fingerprint(&mut s.doc), rebuilt(&mut s));
    let remove = apply(&mut s, vec![Operation::RemoveName { name: rates }]).unwrap();
    assert_eq!(fingerprint(&mut s.doc), rebuilt(&mut s));
    s.doc.undo(&remove.record, &s.functions).unwrap();
    assert_eq!(value(&mut s, "C1"), number(9.0));
    apply(&mut s, vec![set(&a1, 1.0)]).unwrap();
    s.doc.undo(&change.record, &s.functions).unwrap();
    assert_eq!(fingerprint(&mut s.doc), start);
}

#[test]
fn r101_a_rename_that_binds_the_items_own_formula_undoes_and_redoes() {
    let mut s = sheet();
    let made = apply(
        &mut s,
        vec![Operation::AddName {
            name: "Rates".into(),
            content: Named::Value(Slot::new(Value::number(1.0))),
        }],
    )
    .unwrap()
    .made;
    let [Made::Name(rates)] = made[..] else { panic!() };
    apply(&mut s, vec![formula(&Address::name(rates), "=Delta!B2")]).unwrap();
    let start = fingerprint(&mut s.doc);
    let applied = apply(
        &mut s,
        vec![Operation::RenameName {
            name: rates,
            to: "Delta".into(),
        }],
    )
    .unwrap();
    let renamed = fingerprint(&mut s.doc);
    s.doc.undo(&applied.record, &s.functions).unwrap();
    assert_eq!(fingerprint(&mut s.doc), start);
    s.doc.redo(&applied.record, &s.functions).unwrap();
    assert_eq!(fingerprint(&mut s.doc), renamed);
}

/// A Name's content that reads a name nothing holds yet: a formula, and a
/// List with one inside.
fn waiting(text: &str) -> [Slot; 2] {
    let formula = || Slot {
        input: Input::Text(text.into()),
        ..Slot::empty()
    };
    let list = List::from_slots([Slot::new(Value::number(1.0)), formula()]).unwrap();
    [formula(), Slot::new(list.into())]
}

#[test]
fn r101_a_new_name_whose_own_formula_reads_it_undoes_and_redoes() {
    for content in waiting("=Later") {
        let mut s = sheet();
        s.put("C1", "=Later");
        s.recalc();
        let start = fingerprint(&mut s.doc);
        let applied = apply(
            &mut s,
            vec![Operation::AddName {
                name: "Later".into(),
                content: Named::Value(content),
            }],
        )
        .unwrap();
        let added = fingerprint(&mut s.doc);
        for _ in 0..2 {
            s.doc.undo(&applied.record, &s.functions).unwrap();
            assert_eq!(fingerprint(&mut s.doc), start);
            s.doc.redo(&applied.record, &s.functions).unwrap();
            assert_eq!(fingerprint(&mut s.doc), added);
        }
    }
}

#[test]
fn r101_a_rename_to_the_name_a_formula_inside_waits_for_undoes_and_redoes() {
    for content in waiting("=Delta") {
        let mut s = sheet();
        let made = apply(
            &mut s,
            vec![Operation::AddName {
                name: "Rates".into(),
                content: Named::Value(content),
            }],
        )
        .unwrap()
        .made;
        let [Made::Name(name)] = made[..] else { panic!() };
        let start = fingerprint(&mut s.doc);
        let rename = Operation::RenameName {
            name,
            to: "Delta".into(),
        };
        let applied = apply(&mut s, vec![rename]).unwrap();
        let renamed = fingerprint(&mut s.doc);
        for _ in 0..2 {
            s.doc.undo(&applied.record, &s.functions).unwrap();
            assert_eq!(fingerprint(&mut s.doc), start);
            s.doc.redo(&applied.record, &s.functions).unwrap();
            assert_eq!(fingerprint(&mut s.doc), renamed);
        }
    }
}

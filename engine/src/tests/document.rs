//! R10–R16: the document and its blocks.

use super::RemoveProperty;
use crate::document::{DATA, LAYOUT, NAME};
use crate::names::{Namespace, Owner, check_block_name};
use crate::*;

#[test]
fn r10_document_holds_blocks_by_id_and_sheets() {
    let mut doc = Document::new();
    let first = doc.add_block();
    let second = doc.add_block();
    assert_ne!(first, second);
    assert_eq!(doc.blocks().count(), 2);

    let sheet = doc.add_sheet("Revenue").unwrap();
    assert_eq!(doc.sheets()[0].id, sheet);
    assert_eq!(&*doc.sheets()[0].name, "Revenue");
}

#[test]
fn r10_sheet_names_are_unique_without_case_and_not_empty() {
    let mut doc = Document::new();
    let revenue = doc.add_sheet("Revenue").unwrap();
    assert_eq!(doc.add_sheet("REVENUE"), Err(EngineError::NameTaken));
    let costs = doc.add_sheet("Costs").unwrap();
    assert_eq!(doc.rename_sheet(costs, "revenue"), Err(EngineError::NameTaken));
    doc.rename_sheet(revenue, "REVENUE").unwrap();
    assert_eq!(doc.sheets()[0].id, revenue);
    assert_eq!(&*doc.sheets()[0].name, "REVENUE");
    for name in ["", " Revenue", "Revenue ", " "] {
        assert_eq!(
            doc.add_sheet(name).map(|_| ()),
            Err(EngineError::InvalidName),
            "{name:?}"
        );
        assert_eq!(
            doc.rename_sheet(revenue, name),
            Err(EngineError::InvalidName),
            "{name:?}"
        );
    }
    doc.add_sheet("Q1 plan").unwrap();
}

#[test]
fn r10_sheets_are_not_in_the_namespace() {
    let mut doc = Document::new();
    let block = doc.add_block();
    doc.add_sheet("Revenue").unwrap();
    doc.set_block_name(block, "Revenue").unwrap();
    assert_eq!(doc.namespace().owner("revenue"), Some(Owner::Block(block)));
}

#[test]
fn r10_renaming_a_missing_sheet_is_refused_first() {
    let mut doc = Document::new();
    doc.add_sheet("Revenue").unwrap();
    // The id is checked before the name, so a taken or empty name doesn't hide it.
    assert_eq!(doc.rename_sheet(SheetId(9), "Revenue"), Err(EngineError::MissingSheet));
    assert_eq!(doc.rename_sheet(SheetId(9), ""), Err(EngineError::MissingSheet));
}

#[test]
fn r10_document_holds_styles_validations_and_comments() {
    let doc = Document::new();
    assert!(doc.styles().is_empty());
    assert!(doc.validations().is_empty());
    assert_eq!(doc.comments().count(), 0);
}

#[test]
fn r11_block_is_an_object_keyed_by_id() {
    let mut doc = Document::new();
    let id = doc.add_block();
    doc.set_property(id, "title", Slot::new(Value::text("Plan"))).unwrap();
    let object: &Object = doc.block(id).unwrap().object();
    assert_eq!(object.keys().collect::<Vec<_>>(), ["title"]);
}

#[test]
fn r11_renaming_a_block_never_changes_its_id() {
    let mut doc = Document::new();
    let id = doc.add_block();
    doc.set_property(id, "title", Slot::new(Value::text("Plan"))).unwrap();
    doc.set_block_name(id, "Revenue").unwrap();
    doc.set_block_name(id, "Income").unwrap();
    assert_eq!(doc.block_name(id), Some("Income"));
    assert_eq!(doc.blocks().map(|(id, _)| id).collect::<Vec<_>>(), [id]);
    assert!(doc.block(id).unwrap().get("title").is_some());
}

#[test]
fn r11_ids_are_never_reused() {
    let mut doc = Document::new();
    let first = doc.add_block();
    doc.remove_block(first).unwrap();
    assert!(doc.block(first).is_none());
    assert_ne!(doc.add_block(), first);

    let sheet = doc.add_sheet("A sheet").unwrap();
    assert_ne!(doc.add_sheet("Other").unwrap(), sheet);
}

#[test]
fn r11_missing_blocks_are_refused() {
    let mut doc = Document::new();
    let gone = doc.add_block();
    doc.remove_block(gone).unwrap();
    assert_eq!(doc.remove_block(gone).map(|_| ()), Err(EngineError::MissingBlock));
    assert_eq!(
        doc.set_property(gone, "a", Slot::empty()).map(|_| ()),
        Err(EngineError::MissingBlock)
    );
    assert_eq!(doc.set_block_name(gone, "Revenue"), Err(EngineError::MissingBlock));
}

#[test]
fn r12_block_names_share_one_namespace_without_case() {
    let mut doc = Document::new();
    let first = doc.add_block();
    let second = doc.add_block();
    doc.set_block_name(first, "Revenue").unwrap();
    assert!(doc.namespace().is_taken("rEvEnUe"));
    assert_eq!(doc.set_block_name(second, "revenue"), Err(EngineError::NameTaken));
    assert_eq!(doc.block_name(second), None);

    // A block can change the case of its own name.
    doc.set_block_name(first, "revenue").unwrap();
    assert_eq!(doc.block_name(first), Some("revenue"));
}

#[test]
fn r12_rename_and_remove_free_the_old_name() {
    let mut doc = Document::new();
    let first = doc.add_block();
    let second = doc.add_block();
    doc.set_block_name(first, "Revenue").unwrap();
    doc.set_block_name(first, "Income").unwrap();
    doc.set_block_name(second, "Revenue").unwrap();
    doc.remove_block(first).unwrap();
    assert!(!doc.namespace().is_taken("Income"));
    let third = doc.add_block();
    doc.set_block_name(third, "Income").unwrap();
}

#[test]
fn r12_a_refused_rename_keeps_the_old_name() {
    let mut doc = Document::new();
    let first = doc.add_block();
    let second = doc.add_block();
    doc.set_block_name(first, "Revenue").unwrap();
    doc.set_block_name(second, "Income").unwrap();
    assert_eq!(
        doc.set_block_name(second, "REVENUE"),
        Err(EngineError::InvalidBlockName)
    );
    assert_eq!(doc.set_block_name(second, "revenue"), Err(EngineError::NameTaken));
    assert_eq!(doc.block_name(second), Some("Income"));
    assert_eq!(doc.namespace().owner("income"), Some(Owner::Block(second)));
}

#[test]
fn r12_namespace_claims_compare_without_case() {
    let mut names = Namespace::new();
    let (a, b) = (Owner::Block(BlockId(0)), Owner::Block(BlockId(1)));
    names.claim("Revenue", a).unwrap();
    assert_eq!(names.claim("revenue", b), Err(EngineError::NameTaken));
    names.claim("REVENUE", a).unwrap();
    assert!(names.release("rEvEnUe"));
    assert!(!names.is_taken("Revenue"));
}

#[test]
fn r13_all_capital_names_are_refused() {
    for name in ["TAX", "TAX2023", "A1", "XFD1048576", "R1C1", "ÉTÉ", "SALES 2023"] {
        assert_eq!(check_block_name(name), Err(EngineError::InvalidBlockName), "{name}");
    }
}

#[test]
fn r13_numbers_are_refused() {
    for name in ["1", "42", "007"] {
        assert_eq!(check_block_name(name), Err(EngineError::InvalidBlockName), "{name}");
    }
}

#[test]
fn r13_true_and_false_are_refused_in_any_case() {
    for name in ["TRUE", "FALSE", "true", "False"] {
        assert_eq!(check_block_name(name), Err(EngineError::InvalidBlockName), "{name}");
    }
}

#[test]
fn r13_cell_references_are_uppercase_only() {
    // Lower and mixed case cell-like names are names (gate 1).
    for name in ["a1", "r1c1", "Tax2023", "xfd1", "Chart1"] {
        assert_eq!(check_block_name(name), Ok(()), "{name}");
    }
}

#[test]
fn r13_ordinary_names_pass() {
    for name in ["Revenue", "Sales by region", "Ab", "été", "中文"] {
        assert_eq!(check_block_name(name), Ok(()), "{name}");
    }
}

#[test]
fn r13_names_use_letters_digits_and_inner_spaces() {
    for name in [
        "", " Revenue", "Revenue ", "Tax-2023", "a.b", "Q1_total", "x\ty", "A$1", "-3.5", "1e3",
    ] {
        assert_eq!(check_block_name(name), Err(EngineError::InvalidBlockName), "{name:?}");
    }
    for name in ["Sales by region", "Sales  2023", "Été 2", "中文 1"] {
        assert_eq!(check_block_name(name), Ok(()), "{name:?}");
    }
}

#[test]
fn r13_invalid_names_are_refused_by_the_document() {
    let mut doc = Document::new();
    let id = doc.add_block();
    assert_eq!(doc.set_block_name(id, "TAX"), Err(EngineError::InvalidBlockName));
    assert_eq!(doc.block_name(id), None);
}

#[test]
fn r11_the_name_lives_in_the_name_property() {
    let mut doc = Document::new();
    let id = doc.add_block();
    doc.set_block_name(id, "Revenue").unwrap();
    let slot = doc.block(id).unwrap().get(NAME).unwrap();
    assert!(matches!(slot.value(), Some(Value::Literal(Literal::Text(name))) if &**name == "Revenue"));
    assert_eq!(doc.block(id).unwrap().object().keys().collect::<Vec<_>>(), [NAME]);
}

#[test]
fn r11_setting_the_name_property_names_the_block() {
    let mut doc = Document::new();
    let first = doc.add_block();
    let second = doc.add_block();
    doc.set_property(first, NAME, Slot::new(Value::text("Revenue")))
        .unwrap();
    assert_eq!(doc.block_name(first), Some("Revenue"));
    assert!(doc.namespace().is_taken("revenue"));

    // Every name check applies, whichever way the name is set.
    let taken = doc.set_property(second, NAME, Slot::new(Value::text("REVENUE")));
    assert_eq!(taken.map(|_| ()), Err(EngineError::InvalidBlockName));
    let taken = doc.set_property(second, NAME, Slot::new(Value::text("revenue")));
    assert_eq!(taken.map(|_| ()), Err(EngineError::NameTaken));
    let not_text = doc.set_property(second, NAME, Slot::new(Value::number(1.0)));
    assert_eq!(not_text.map(|_| ()), Err(EngineError::InvalidBlockName));
    assert_eq!(doc.block_name(second), None);

    // Removing the name frees it.
    doc.remove_property(first, NAME).unwrap().unwrap();
    assert_eq!(doc.block_name(first), None);
    doc.set_block_name(second, "Revenue").unwrap();
}

#[test]
fn r12_a_table_is_named_by_its_block() {
    let mut doc = Document::new();
    let id = doc.add_block();
    doc.set_property(id, DATA, Slot::new(Table::new(&["Name"]).unwrap().into()))
        .unwrap();
    doc.set_block_name(id, "Orders").unwrap();
    assert_eq!(doc.namespace().owner("orders"), Some(Owner::Block(id)));
}

#[test]
fn r14_underscore_properties_are_stored_and_readable() {
    let mut doc = Document::new();
    let id = doc.add_block();
    doc.set_property(id, "_plugin", Slot::new(Value::text("chart")))
        .unwrap();
    let value = doc.block(id).unwrap().get("_plugin").unwrap().value().unwrap();
    assert!(matches!(value, Value::Literal(Literal::Text(text)) if &**text == "chart"));
}

#[test]
fn r15_moving_a_block_edits_only_layout() {
    let mut doc = Document::new();
    let id = doc.add_block();
    doc.set_property(id, "title", Slot::new(Value::text("Plan"))).unwrap();
    let mut grid = Grid::new();
    grid.set(0, 0, Slot::new(Value::number(1.0))).unwrap();
    doc.set_property(id, DATA, Slot::new(grid.into())).unwrap();

    let before = doc.block(id).unwrap().clone();
    let mut layout = Object::new();
    layout.set("x", Slot::new(Value::number(80.0))).unwrap();
    doc.set_property(id, LAYOUT, Slot::new(layout.into())).unwrap();

    let after = doc.block(id).unwrap();
    for key in before.object().keys() {
        assert!(
            same_slot(before.get(key).unwrap(), after.get(key).unwrap()),
            "{key} changed"
        );
    }
    assert_eq!(after.object().len(), before.object().len() + 1);
}

#[test]
fn r16_a_database_is_a_plain_table() {
    // R16: there is no database kind; a database is stored as a Table.
    assert!(
        !ValueKind::ALL
            .iter()
            .any(|kind| kind.model_name().eq_ignore_ascii_case("database"))
    );
    let mut doc = Document::new();
    let id = doc.add_block();
    let table = Table::new(&["Name", "Email"]).unwrap();
    doc.set_property(id, DATA, Slot::new(table.into())).unwrap();
    assert_eq!(
        doc.block(id).unwrap().get(DATA).unwrap().value().unwrap().kind(),
        ValueKind::Table
    );
}

fn same_slot(a: &Slot, b: &Slot) -> bool {
    let same_value = match (a.value().unwrap(), b.value().unwrap()) {
        (Value::Grid(x), Value::Grid(y)) => std::ptr::eq(&**x, &**y),
        (Value::Literal(x), Value::Literal(y)) => x == y,
        _ => false,
    };
    same_value && a.style == b.style && a.validation == b.validation
}

#[test]
fn r90_an_empty_object_is_one_level() {
    assert_eq!(Object::default().depth(), 1);
    assert_eq!(Object::new().depth(), 1);
    let mut object = Object::default();
    object.set("a", Slot::new(Value::number(1.0))).unwrap();
    object.remove("a").unwrap();
    assert_eq!(object.depth(), 1);
}

#[test]
fn r13_a_letter_is_any_unicode_letter_and_a_digit_is_ascii() {
    for name in ["매출", "İstanbul", "Ελλάδα", "Gelir 2023", "Ventes 3", "Doğu"] {
        assert_eq!(check_block_name(name), Ok(()), "{name}");
    }
    // "²", Arabic-Indic, Devanagari and full-width digits are not digits here.
    for name in ["x²", "Sales٣", "Q१", "Q１"] {
        assert_eq!(check_block_name(name), Err(EngineError::InvalidBlockName), "{name}");
    }
}

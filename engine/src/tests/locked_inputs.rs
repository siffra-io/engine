//! R243: the input fields of a locked block. `_inputs` lists the Properties
//! that take a value while the block is locked, and a `data` that is an
//! Object is closed whole.

use super::fingerprint::fingerprint;
use super::wire::Page;
use crate::file::{KeptFile, open, save};
use crate::*;

/// A locked Form "Inputs": the input fields growth (1) and linked (=Sums!A1),
/// a Property note (5) that isn't one, and settings in its `data`.
pub(super) struct Form {
    pub(super) page: Page,
    pub(super) form: BlockId,
    pub(super) sums: BlockId,
}

impl Form {
    pub(super) fn unlocked() -> Form {
        Form::on(Page::new())
    }

    pub(super) fn on(mut page: Page) -> Form {
        let form = page.grid("Inputs", &[]);
        let sums = page.grid("Sums", &[(0, 0, "5"), (1, 0, "=A1*2")]);
        let mut this = Form { page, form, sums };
        let mut rows = Table::new(&["Kind"]).unwrap();
        super::PushRow::push_row(&mut rows, vec![Slot::new(Value::text("number"))]).unwrap();
        let mut settings = Object::new();
        settings.set("title", Slot::new(Value::text("Costs"))).unwrap();
        settings.set("fields", Slot::new(rows.into())).unwrap();
        settings.set("order", Slot::new(names(&["growth"]))).unwrap();
        this.put("data", settings.into());
        this.put("growth", Value::number(1.0));
        this.put("note", Value::number(5.0));
        this.put("linked", Value::Empty);
        let linked = this.at("linked");
        this.page.apply(vec![Operation::SetFormula {
            at: linked,
            text: "=Sums!A1".into(),
        }]);
        this
    }

    fn new() -> Form {
        let mut this = Form::unlocked();
        this.put("_inputs", names(&["growth", "linked"]));
        this.put("_locked", Value::boolean(true));
        this
    }

    /// The Form, locked, with something else in `_inputs`.
    fn with_inputs(inputs: Value) -> Form {
        let mut this = Form::unlocked();
        this.put("_inputs", inputs);
        this.put("_locked", Value::boolean(true));
        this
    }

    pub(super) fn at(&mut self, name: &str) -> Address {
        let key = self.page.engine.document_mut().keys.intern(name);
        Address::block(self.form).then(Step::Key(key))
    }

    fn setting(&mut self, name: &str) -> Address {
        let key = self.page.engine.document_mut().keys.intern(name);
        self.at("data").then(Step::Key(key))
    }

    pub(super) fn put(&mut self, name: &str, value: Value) {
        let at = self.at(name);
        self.page.apply(vec![Operation::SetProperty {
            at,
            slot: Slot::new(value),
        }]);
    }

    pub(super) fn type_in(&mut self, name: &str, value: Value) -> Operation {
        Operation::SetValue {
            at: self.at(name),
            value,
        }
    }

    pub(super) fn send(&mut self, operations: Vec<Operation>) -> Result<Changes, EngineError> {
        match self.page.send(Request::Apply(Transaction::new(operations))) {
            Reply::Apply(answer) => answer,
            other => panic!("{other:?}"),
        }
    }

    /// The operations answer `block_locked` and the document is as it was.
    pub(super) fn closed(&mut self, operations: Vec<Operation>) {
        let before = fingerprint(self.page.engine.document_mut());
        let what = format!("{operations:?}");
        match self.send(operations) {
            Err(error) => assert_eq!(error, EngineError::BlockLocked, "{what}"),
            Ok(_) => panic!("not refused: {what}"),
        }
        assert_eq!(fingerprint(self.page.engine.document_mut()), before);
    }

    pub(super) fn reads(&mut self, name: &str) -> Value {
        let at = self.at(name);
        self.page.engine.document().result(&at).unwrap().value
    }

    pub(super) fn access(&mut self, access: Access) {
        assert!(matches!(
            self.page.send(Request::SetAccess(access)),
            Reply::SetAccess(Ok(()))
        ));
    }
}

pub(super) fn names(names: &[&str]) -> Value {
    let slots: Vec<Slot> = names.iter().map(|name| Slot::new(Value::text(name))).collect();
    List::from_slots(slots).unwrap().into()
}

#[test]
fn r243_an_input_field_takes_a_value_a_choice_and_nothing() {
    let mut form = Form::new();
    for value in [
        Value::number(2.0),
        Value::text("North"),
        names(&["North"]),
        Value::Empty,
    ] {
        let operation = form.type_in("growth", value.clone());
        form.send(vec![operation]).unwrap();
        assert_eq!(format!("{:?}", form.reads("growth")), format!("{value:?}"));
        assert!(form.page.engine.document().block_locked(form.form));
    }
}

#[test]
fn r243_typing_in_an_input_field_is_one_undo_step() {
    let mut form = Form::new();
    let before = fingerprint(form.page.engine.document_mut());
    let operation = form.type_in("growth", Value::number(2.0));
    let record = form.send(vec![operation]).unwrap().record;
    let after = fingerprint(form.page.engine.document_mut());
    form.access(Access::Other);
    assert!(matches!(
        form.page.send(Request::Undo(record.clone())),
        Reply::Undo(Ok(_))
    ));
    assert_eq!(fingerprint(form.page.engine.document_mut()), before);
    assert!(matches!(form.page.send(Request::Redo(record)), Reply::Redo(Ok(_))));
    assert_eq!(fingerprint(form.page.engine.document_mut()), after);
}

#[test]
fn r243_every_other_change_to_an_input_field_is_refused() {
    let mut form = Form::new();
    let at = form.at("growth");
    for operation in [
        Operation::SetFormula {
            at: at.clone(),
            text: "=1".into(),
        },
        Operation::SetProperty {
            at: at.clone(),
            slot: Slot::new(Value::number(3.0)),
        },
        Operation::RemoveProperty { at: at.clone() },
        Operation::RenameProperty {
            at: at.clone(),
            name: "rate".into(),
        },
        Operation::SetStyle {
            at: at.clone(),
            style: None,
        },
        Operation::SetValidation {
            at: at.clone(),
            validation: None,
        },
        // Inside what the field holds: only the field as a whole is open.
        Operation::SetValue {
            at: at.then(Step::Item(0)),
            value: Value::number(3.0),
        },
    ] {
        form.closed(vec![operation]);
    }
}

#[test]
fn r243_a_field_with_a_formula_is_closed_and_the_cell_it_reads_is_the_cells_own_matter() {
    let mut form = Form::new();
    let operation = form.type_in("linked", Value::number(3.0));
    form.closed(vec![operation]);
    let (a1, a2) = (form.page.cell(form.sums, 0, 0), form.page.cell(form.sums, 1, 0));
    let typed = |at: &Address| Operation::SetValue {
        at: at.clone(),
        value: Value::number(6.0),
    };
    form.send(vec![typed(&a1)]).unwrap();
    assert_eq!(
        format!("{:?}", form.reads("linked")),
        format!("{:?}", Value::number(6.0))
    );
    // The cell's own block is locked too: a plain value yes, a formula no.
    let key = form.page.engine.document_mut().keys.intern("_locked");
    form.page.apply(vec![Operation::SetProperty {
        at: Address::block(form.sums).then(Step::Key(key)),
        slot: Slot::new(Value::boolean(true)),
    }]);
    form.send(vec![typed(&a1)]).unwrap();
    form.closed(vec![typed(&a2)]);
}

#[test]
fn r243_a_property_not_listed_and_the_list_itself_are_closed() {
    let mut form = Form::new();
    for name in ["note", "_inputs", "_layout", "data"] {
        let operation = form.type_in(name, Value::number(3.0));
        form.closed(vec![operation]);
    }
    let at = form.at("_inputs");
    for operation in [
        Operation::SetProperty {
            at: at.clone(),
            slot: Slot::new(names(&["note"])),
        },
        Operation::RemoveProperty { at: at.clone() },
        Operation::InsertItems {
            list: at.clone(),
            at: 0,
            items: vec![Slot::new(Value::text("note"))],
        },
        Operation::SetValue {
            at: at.then(Step::Item(0)),
            value: Value::text("note"),
        },
    ] {
        form.closed(vec![operation]);
    }
}

#[test]
fn r243_a_name_compares_without_case_and_one_that_isnt_there_opens_nothing() {
    let mut form = Form::with_inputs(names(&["GROWTH", "gone"]));
    let growth = form.type_in("growth", Value::number(2.0));
    form.send(vec![growth]).unwrap();
    let gone = form.type_in("gone", Value::number(2.0));
    form.closed(vec![gone]);
}

#[test]
fn r243_data_and_hidden_names_in_the_list_count_for_nothing() {
    let mut form = Form::with_inputs(names(&["data", "DATA", "_inputs", "_layout", "_locked", "_return"]));
    form.access(Access::Editing);
    form.put("_return", Value::text("growth"));
    form.access(Access::Owner);
    for name in ["data", "_inputs", "_layout", "_return", "growth"] {
        let operation = form.type_in(name, Value::number(3.0));
        form.closed(vec![operation]);
    }
    // The lock stays the owner's.
    form.access(Access::Other);
    let operation = form.type_in("_locked", Value::boolean(false));
    assert_eq!(form.send(vec![operation]).unwrap_err(), EngineError::OwnerOnly);
}

#[test]
fn r243_without_a_list_no_property_is_open() {
    for inputs in [Value::Empty, Value::text("growth"), Value::boolean(true)] {
        let mut form = Form::with_inputs(inputs);
        let operation = form.type_in("growth", Value::number(2.0));
        form.closed(vec![operation]);
    }
    let mut form = Form::unlocked();
    form.put("_locked", Value::boolean(true));
    let operation = form.type_in("growth", Value::number(2.0));
    form.closed(vec![operation]);
    // A formula there is no List either.
    let mut form = Form::unlocked();
    form.put("_inputs", Value::Empty);
    let at = form.at("_inputs");
    form.page.apply(vec![Operation::SetFormula {
        at,
        text: r#"="growth""#.into(),
    }]);
    form.put("_locked", Value::boolean(true));
    let operation = form.type_in("growth", Value::number(2.0));
    form.closed(vec![operation]);
}

#[test]
fn r243_the_settings_of_a_locked_block_are_closed_whole() {
    let mut form = Form::new();
    let (title, fields, order) = (form.setting("title"), form.setting("fields"), form.setting("order"));
    let kind = fields.clone().then(Step::Field(FieldId(0), 0));
    for operation in [
        Operation::SetValue {
            at: title,
            value: Value::text("Mine"),
        },
        Operation::SetValue {
            at: kind,
            value: Value::text("text"),
        },
        Operation::InsertRows {
            table: fields.clone(),
            at: 1,
            rows: vec![vec![Slot::empty()]],
        },
        Operation::DeleteRows {
            table: fields,
            at: 0,
            count: 1,
        },
        Operation::InsertItems {
            list: order.clone(),
            at: 0,
            items: vec![Slot::empty()],
        },
        Operation::DeleteItems {
            list: order,
            at: 0,
            count: 1,
        },
    ] {
        form.closed(vec![operation.clone()]);
        // Unlocked, each of them is an edit like any other.
        form.access(Access::Editing);
        let record = form.send(vec![operation]).unwrap().record;
        assert!(matches!(form.page.send(Request::Undo(record)), Reply::Undo(Ok(_))));
        form.access(Access::Owner);
    }
    // Nor does a paste reach them.
    let before = fingerprint(form.page.engine.document_mut());
    let paste = Operation::CopyCells {
        from: form.sums,
        rows: (0, 0),
        columns: (0, 0),
        to: form.form,
        at: (0, 0),
    };
    assert!(form.send(vec![paste]).is_err());
    assert_eq!(fingerprint(form.page.engine.document_mut()), before);
}

#[test]
fn r243_a_press_that_touches_a_closed_property_changes_nothing() {
    let mut form = Form::new();
    let operations = vec![
        form.type_in("growth", Value::number(9.0)),
        form.type_in("note", Value::number(9.0)),
    ];
    form.closed(operations);
}

#[test]
fn r243_someone_who_isnt_the_owner_fills_in_and_cant_unlock() {
    let mut form = Form::new();
    form.access(Access::Other);
    let operation = form.type_in("growth", Value::number(4.0));
    form.send(vec![operation]).unwrap();
    let operation = form.type_in("note", Value::number(4.0));
    form.closed(vec![operation]);
    let at = form.at("_locked");
    assert_eq!(
        form.send(vec![Operation::RemoveProperty { at }]).unwrap_err(),
        EngineError::OwnerOnly
    );
}

#[test]
fn r243_a_saved_form_opens_with_its_input_fields() {
    let mut form = Form::new();
    let functions = super::recalc::functions();
    let saved = save(form.page.engine.document_mut(), &functions, false, &KeptFile::default()).bytes;
    let (doc, _, _) = open(&saved, &functions).unwrap();
    *form.page.engine.document_mut() = doc;
    let operation = form.type_in("growth", Value::number(4.0));
    form.send(vec![operation]).unwrap();
    let operation = form.type_in("note", Value::number(4.0));
    form.closed(vec![operation]);
}

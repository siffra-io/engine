//! R199: a formula that is in a document opens again from its file, whatever
//! has changed since it was typed: the same text, and the same result.

use super::PushRow;
use crate::document::DATA;
use crate::file::{KeptFile, open, save};
use crate::functions::Functions;
use crate::*;

/// Blocks, each a Grid but for the Tables, and what a file gives back.
struct Book {
    doc: Document,
    functions: Functions,
}

impl Book {
    fn new() -> Book {
        Book {
            doc: Document::new(),
            functions: super::recalc::functions(),
        }
    }

    fn run(&mut self, operations: Vec<Operation>) -> Vec<Made> {
        self.doc
            .apply(Transaction::new(operations), &self.functions)
            .unwrap()
            .made
    }

    fn block(&mut self, name: &str, value: Value) -> BlockId {
        let made = self.run(vec![Operation::AddBlock]);
        let Made::Block(block) = made[0] else { panic!("a block") };
        let at = self.at(block, DATA);
        self.run(vec![
            Operation::RenameBlock {
                block,
                name: name.into(),
            },
            Operation::SetProperty {
                at,
                slot: Slot::new(value),
            },
        ]);
        block
    }

    fn grid(&mut self, name: &str) -> BlockId {
        self.block(name, Grid::new().into())
    }

    fn table(&mut self, name: &str, fields: &[&str]) -> BlockId {
        let mut table = Table::new(fields).unwrap();
        for n in [3.0, 5.0] {
            let row = fields.iter().map(|_| Slot::new(Value::number(n))).collect();
            table.push_row(row).unwrap();
        }
        self.block(name, table.into())
    }

    fn at(&mut self, block: BlockId, key: &str) -> Address {
        Address::block(block).then(Step::Key(self.doc.keys.intern(key)))
    }

    fn cell(&mut self, block: BlockId, row: u32) -> Address {
        self.at(block, DATA).then(Step::Cell(row, 0))
    }

    fn formula(&mut self, at: &Address, text: &str) {
        self.run(vec![Operation::SetFormula {
            at: at.clone(),
            text: text.into(),
        }]);
    }

    fn rename(&mut self, block: BlockId, name: &str) {
        self.run(vec![Operation::RenameBlock {
            block,
            name: name.into(),
        }]);
    }

    /// Saves and opens: every formula has its text, and one that showed
    /// `#REF!` as its text still does.
    #[track_caller]
    fn reopens_as_written(&mut self) {
        let texts = |lines: Vec<String>| -> Vec<String> {
            let text = |line: &String| line.split_once("} =").unwrap().1.split(' ').next().unwrap().to_string();
            lines.iter().map(text).collect()
        };
        let before = texts(self.shown());
        let saved = self.saved();
        self.open(&saved);
        assert_eq!(texts(self.shown()), before);
        assert!(self.saved() == saved, "saved again, the same bytes");
    }

    /// Every formula's address, text and result.
    fn shown(&mut self) -> Vec<String> {
        self.doc.recalc(&self.functions);
        let slots = self.doc.formula_slots();
        slots
            .iter()
            .map(|at| {
                let formula = self.doc.formula_at(at).unwrap();
                let text = self.doc.formula_text(&formula, at, &self.functions).unwrap();
                let result = super::fingerprint::answer(self.doc.result(at));
                super::file_fuzz::spelled(&self.doc, &format!("{at:?} {text} {result}"))
            })
            .collect()
    }

    /// As `save` on the wire does: every waiting line shift first.
    fn saved(&mut self) -> Vec<u8> {
        self.doc.settle_busy(true);
        save(&self.doc, &self.functions, false, &KeptFile::default()).bytes
    }

    #[track_caller]
    fn open(&mut self, file: &[u8]) {
        self.doc = open(file, &self.functions).expect("the file opens").0;
    }

    /// Saves and opens: the same formulas and results, and the same bytes
    /// when saved again. Answers the formulas.
    #[track_caller]
    fn reopens(&mut self) -> Vec<String> {
        let before = self.shown();
        let saved = self.saved();
        self.open(&saved);
        assert_eq!(self.shown(), before);
        assert!(self.saved() == saved, "saved again, the same bytes");
        before
    }

    #[track_caller]
    fn reopens_with(&mut self, text: &str, shows: &str) {
        let shown = self.reopens();
        assert!(
            shown.iter().any(|line| line.contains(text) && line.contains(shows)),
            "{text} {shows}: {shown:?}"
        );
    }
}

#[test]
fn r199_a_field_a_later_table_lacks_opens() {
    let mut book = Book::new();
    let sales = book.grid("Sales");
    let at = book.cell(sales, 0);
    book.formula(&at, "=TESTSUM(Later[X])");
    let later = book.table("Later", &["Card", "Points"]);
    book.reopens_with("=TESTSUM(Later[X])", "Ref");
    // The opened document still waits for the field.
    let table = book.at(later, DATA);
    book.run(vec![Operation::RenameField {
        table,
        field: FieldId(1),
        name: "X".into(),
    }]);
    let saved = book.saved();
    book.open(&saved);
    let shown = book.shown();
    assert!(
        shown[0].contains("=TESTSUM(Later[X]) Literal(Number(8.0))"),
        "{shown:?}"
    );
}

/// A Name that holds a Table, or points at one, is read as typed.
#[test]
fn r199_fields_of_a_name_open() {
    for text in [
        "=TESTSUM(Rates[Points])",
        "=TESTSUM(Rates[Card,Points])",
        "=TESTSUM(Rates['Card':'Points'])",
        "=Rates[Points][2]",
        "=TESTSUM(Rates[Points][1:2])",
    ] {
        for points in [false, true] {
            let mut book = Book::new();
            let sales = book.grid("Sales");
            let board = book.table("Board", &["Card", "Points"]);
            let table = book.at(board, DATA);
            let content = if points {
                Named::Reference(Reference::new(table))
            } else {
                Named::Value(book.doc.peek(&table).unwrap())
            };
            book.run(vec![Operation::AddName {
                name: "Rates".into(),
                content,
            }]);
            let at = book.cell(sales, 0);
            book.formula(&at, text);
            book.reopens_with(text.split('[').next().unwrap(), "Number");
        }
    }
}

#[test]
fn r199_a_table_renamed_to_a_waiting_name_opens() {
    for text in [
        "=TESTSUM(Later[X])",
        "=Later[X][2]",
        "=Later[@X]",
        "=TESTSUM(Later[X, Y])",
        "=TESTSUM(Later[3:9])",
        "=Later[7]",
        "=Later.data[X]",
    ] {
        let mut book = Book::new();
        let sales = book.grid("Sales");
        let board = book.table("Board", &["Card", "Points"]);
        let at = book.cell(sales, 0);
        book.formula(&at, text);
        book.rename(board, "Later");
        book.reopens();
    }
}

#[test]
fn r199_a_grid_a_list_and_a_number_under_a_waiting_name_open() {
    for text in [
        "=Later[X]",
        "=Later[@X]",
        "=Later[2][3]",
        "=Later!B2",
        "=Later.data.x",
        "=Later.data[4]",
    ] {
        for value in [
            Value::from(Grid::new()),
            Value::from(List::from_slots([Slot::new(Value::number(1.0))]).unwrap()),
            Value::from(Array::new(2, 2).unwrap()),
            Value::from(Object::new()),
            Value::number(5.0),
        ] {
            let mut book = Book::new();
            let sales = book.grid("Sales");
            let at = book.cell(sales, 0);
            book.formula(&at, text);
            book.block("Later", value);
            book.reopens_as_written();
        }
    }
}

#[test]
fn r199_a_value_replaced_by_another_kind_opens() {
    let list = || {
        let item = List::from_slots([Slot::new(Value::number(1.0)), Slot::new(Value::number(2.0))]).unwrap();
        Value::from(List::from_slots([Slot::new(item.into()), Slot::new(Value::number(4.0))]).unwrap())
    };
    let table = || Value::from(Table::new(&["Card"]).unwrap());
    let array = || Value::from(Array::new(2, 3).unwrap());
    let texts = [
        "=this.old[1][2]",
        "=TESTSUM(this.old[1][1:2])",
        "=TESTSUM(this.old[1:2][1])",
        "=TESTSUM(this.old[1:2][2:3])",
        "=TESTSUM(this.old[1:2])",
    ];
    for text in texts {
        for first in [list(), array()] {
            for then in [
                table(),
                list(),
                array(),
                Value::number(1.0),
                Value::Empty,
                List::new().into(),
            ] {
                let mut book = Book::new();
                let sales = book.grid("Sales");
                let old = book.at(sales, "old");
                book.run(vec![Operation::SetProperty {
                    at: old.clone(),
                    slot: Slot::new(first.clone()),
                }]);
                let at = book.cell(sales, 0);
                // A List has no `[a:b][c]`.
                if book.doc.compile(text, &at, &book.functions).is_err() {
                    continue;
                }
                book.formula(&at, text);
                book.run(vec![Operation::SetProperty {
                    at: old,
                    slot: Slot::new(then),
                }]);
                book.reopens_as_written();
            }
        }
    }
}

#[test]
fn r199_a_formula_a_rename_made_long_opens() {
    let mut book = Book::new();
    let sales = book.grid("Sales");
    let board = book.grid("B2b");
    let at = book.cell(sales, 0);
    book.formula(&at, &format!("=B2b!A1{}", "+B2b!A1".repeat(1000)));
    book.rename(board, "A much longer name for the board");
    let shown = book.reopens();
    assert!(shown[0].len() > 8192 * 3);
}

/// Every place a formula can be: a cell, a property, a calculated field, a
/// Name, a rule, a look and a comment, each reading a field that isn't in the
/// Table which took the name.
#[test]
fn r199_every_holder_of_a_formula_opens() {
    let text = || super::wire::formula_text("=TESTSUM(Later[X])+TESTSUM(Later[@X])");
    let object = |key: &str| {
        let mut object = Object::new();
        object.set(key, text()).unwrap();
        object
    };
    let mut book = Book::new();
    let sales = book.table("Sales", &["Card", "Points"]);
    let table = book.at(sales, DATA);
    let goal = book.at(sales, "goal");
    let mut message = object("extra");
    for key in ["content", "person"] {
        message.set(key, Slot::new(Value::text("t"))).unwrap();
    }
    message
        .set("timestamp", Slot::new(Value::text("2026-11-03T05:00:00")))
        .unwrap();
    let mut rule = object("value");
    rule.set("allow", Slot::new(Value::text("decimal"))).unwrap();
    rule.set("op", Slot::new(Value::text("at_least"))).unwrap();
    book.run(vec![
        Operation::SetProperty {
            at: goal.clone(),
            slot: Slot::new(object("inner").into()),
        },
        Operation::SetFieldFormula {
            table: table.clone(),
            field: FieldId(1),
            text: Some("=TESTSUM(Later[X])+Later[@X]".into()),
        },
        Operation::AddName {
            name: "Rate".into(),
            content: Named::Value(text()),
        },
        Operation::AddValidation { object: rule },
        Operation::AddStyle {
            look: LookParts {
                fill: Some(object("n")),
                ..LookParts::default()
            },
        },
        Operation::SetValidation {
            at: goal.clone(),
            validation: Some(ValidationId(1)),
        },
        Operation::SetStyle {
            at: goal,
            style: Some(StyleId(1)),
        },
        Operation::AddComment { anchor: table, message },
    ]);
    book.table("Later", &["A", "B"]);
    assert_eq!(book.reopens().len(), 4);
    assert!(book.doc.styles().look(StyleId(1)).is_some());
    assert!(book.doc.validations().get(ValidationId(1)).is_some());
    assert_eq!(book.doc.comments().count(), 1);
}

fn filled(text: &str) -> Operation {
    let mut fill = Object::new();
    fill.set("color", super::wire::formula_text(text)).unwrap();
    Operation::AddStyle {
        look: LookParts {
            fill: Some(fill),
            ..LookParts::default()
        },
    }
}

/// Two looks with a formula each, for one part of a look.
#[test]
fn r199_looks_with_formulas_open() {
    let mut book = Book::new();
    let sales = book.grid("Sales");
    let (plan, costs) = (book.grid("Plan"), book.grid("Costs"));
    book.run(vec![filled("=Plan!A1"), filled("=Costs!A1")]);
    for id in [1, 2] {
        let at = book.cell(sales, id);
        book.run(vec![Operation::SetStyle {
            at,
            style: Some(StyleId(id)),
        }]);
    }
    let fills = |book: &Book| -> Vec<String> {
        let fill = |id| {
            let look = book.doc.styles().look(StyleId(id)).unwrap();
            let fill = book
                .doc
                .styles()
                .part(crate::styles::PartKind::Fill, look.fill.unwrap());
            let fill = book.doc.printed_object(fill.unwrap(), None, &book.functions).unwrap();
            format!("{:?}", fill.get("color").unwrap().input)
        };
        vec![fill(1), fill(2)]
    };
    let both = [r#"Text("=Plan!A1")"#, r#"Text("=Costs!A1")"#];
    assert_eq!(fills(&book), both);
    book.reopens();
    assert_eq!(fills(&book), both);
    // Written alike once both blocks are gone, and still two looks.
    book.run(vec![
        Operation::RemoveBlock { block: plan },
        Operation::RemoveBlock { block: costs },
    ]);
    book.reopens();
    assert_eq!(fills(&book), [r##"Text("=#REF!")"##; 2]);
}

/// A call follows its Name to a name that can't be typed before a bracket.
#[test]
fn r199_a_call_of_a_renamed_name_opens() {
    for name in ["Double it", "Sum", "2x", "Previous", "Let", "If"] {
        let mut book = Book::new();
        let sales = book.grid("Sales");
        let made = book.run(vec![Operation::AddName {
            name: "Twice".into(),
            content: Named::Value(super::wire::formula_text("=LAMBDA(x, x*2)")),
        }]);
        let Made::Name(id) = made[0] else { panic!("a Name") };
        let at = book.cell(sales, 0);
        book.formula(&at, "=Twice(4)+1");
        book.run(vec![Operation::RenameName {
            name: id,
            to: name.into(),
        }]);
        book.reopens_with("(4)+1", "Number(9.0)");
    }
}

/// A Name whose cell was deleted doesn't find the cell that took its place.
#[test]
fn r199_a_name_of_a_deleted_cell_opens() {
    let mut book = Book::new();
    let sales = book.grid("Sales");
    let first = book.cell(sales, 0);
    let second = book.cell(sales, 1);
    let reader = book.cell(sales, 5);
    book.run(vec![
        Operation::AddName {
            name: "Rate".into(),
            content: Named::Reference(Reference::new(first)),
        },
        Operation::SetValue {
            at: second,
            value: Value::number(7.0),
        },
        Operation::SetFormula {
            at: reader,
            text: "=Rate".into(),
        },
        Operation::DeleteLines {
            block: sales,
            axis: Axis::Rows,
            at: 0,
            count: 1,
        },
    ]);
    book.reopens_with("=Rate", "Ref");
}

/// A function of a later engine, saved while it was none.
#[test]
fn r199_a_function_with_other_arguments_opens() {
    let mut book = Book::new();
    let sales = book.grid("Sales");
    let at = book.cell(sales, 0);
    let before = book.functions.clone();
    book.functions = Functions::new();
    book.formula(&at, "=TESTIF(1)");
    let saved = book.saved();
    book.functions = before;
    book.open(&saved);
    let shown = book.shown();
    assert!(
        shown[0].contains("=TESTIF(1) Error(ErrorValue { kind: Name"),
        "{shown:?}"
    );
}

/// A text that isn't a formula at all is still a damaged file's.
#[test]
fn r199_a_text_that_is_no_formula_is_refused() {
    let mut book = Book::new();
    let sales = book.table("Sales", &["X"]);
    let at = book.at(sales, DATA);
    for text in ["=1+", "=Sales[", "=Sales[X", "=Sales[X].", "=(1", "1"] {
        assert!(book.doc.compile_saved(text, &at, &book.functions).is_err(), "{text}");
    }
}

/// A field renamed to a name with the marks a reference is written with.
#[test]
fn r199_fields_with_marks_in_their_names_open() {
    let texts = [
        "=[@Points]",
        "=Board[@Points]",
        "=PREVIOUS([@Points])",
        "=TESTSUM(Board[Points])",
        "=TESTSUM(this.data[Points][1:2])",
        "=Board[Points][2]",
        "=TESTSUM(Board[Points:Card])",
        "=TESTSUM(Board[Points,Card])",
    ];
    for name in [
        "a]b",
        "@Total",
        "@x",
        "'q",
        "[z",
        "a[b]c",
        "a]",
        "]",
        "a:b",
        "a,b",
        "1:2",
        "2",
        "x]*[@Card",
        "[x]",
    ] {
        for text in texts {
            let mut book = Book::new();
            let board = book.table("Board", &["Card", "Points", "Left"]);
            let table = book.at(board, DATA);
            let sales = book.grid("Sales");
            let at = if text.contains('@') || text.contains("this") {
                table.clone().then(Step::Field(FieldId(2), 1))
            } else {
                book.cell(sales, 0)
            };
            book.formula(&at, text);
            book.run(vec![Operation::RenameField {
                table,
                field: FieldId(1),
                name: name.into(),
            }]);
            book.reopens_with("", "Number");
        }
    }
}

//! Step 7: the engine's language (R110–R113), each rule through bytes.

use super::PushRow;
use super::fingerprint::fingerprint;
use super::recalc::functions;
use crate::wire::bytes::{ByteReader, ByteWriter, HEADER};
use crate::wire::codes::{ANSWER, MessageKind, QuestionKind, UNREADABLE, flag, kind, lane, resolve};
use crate::wire::references::KeyTable;
use crate::wire::reply::read_reply;
use crate::wire::request::write_request;
use crate::wire::values::{read_value, write_value};
use crate::*;

fn clock() -> f64 {
    0.0
}

pub(super) struct Page {
    pub(super) engine: Engine,
    pub(super) data: KeyId,
    id: u32,
}

impl Page {
    pub(super) fn new() -> Page {
        Self::with_functions(functions())
    }

    pub(super) fn with_functions(functions: Functions) -> Page {
        let mut engine = Engine::new(functions, clock);
        let data = engine.document_mut().keys.intern("data");
        Page { engine, data, id: 0 }
    }

    /// Sends a request through bytes and reads the answer back.
    pub(super) fn send(&mut self, request: Request) -> Reply {
        self.id += 1;
        let bytes = write_request(&request, self.id, self.engine.document().keys()).expect("writes");
        let answer = self.engine.answer(&bytes);
        let mut keys = self.engine.document().keys().clone();
        let (id, reply) = read_reply(&answer, &mut keys).expect("the answer reads");
        assert_eq!(id, self.id);
        reply
    }

    pub(super) fn apply(&mut self, operations: Vec<Operation>) -> Changes {
        match self.send(Request::Apply(Transaction::new(operations))) {
            Reply::Apply(Ok(changes)) => changes,
            other => panic!("apply: {other:?}"),
        }
    }

    pub(super) fn ask(&mut self, asked: Asked) -> Result<Answer, EngineError> {
        match self.send(Request::Ask(vec![asked])) {
            Reply::Ask(mut answers) => answers.remove(0).1,
            other => panic!("ask: {other:?}"),
        }
    }

    pub(super) fn cell(&self, block: BlockId, row: u32, column: u32) -> Address {
        Address::block(block)
            .then(Step::Key(self.data))
            .then(Step::Cell(row, column))
    }

    /// A block named `name` with a Grid, and the given cells.
    pub(super) fn grid(&mut self, name: &str, cells: &[(u32, u32, &str)]) -> BlockId {
        let new = BlockId::made_by(0);
        let mut operations = vec![
            Operation::AddBlock,
            Operation::SetProperty {
                at: Address::block(new).then(Step::Key(self.data)),
                slot: Slot::new(Grid::new().into()),
            },
            Operation::RenameBlock {
                block: new,
                name: name.to_string(),
            },
        ];
        for &(row, column, input) in cells {
            let at = self.cell(new, row, column);
            operations.push(if input.starts_with('=') {
                Operation::SetFormula {
                    at,
                    text: input.to_string(),
                }
            } else if let Ok(n) = input.parse::<f64>() {
                Operation::SetValue {
                    at,
                    value: Value::number(n),
                }
            } else {
                Operation::SetValue {
                    at,
                    value: Value::text(input),
                }
            });
        }
        match self.apply(operations).made[0] {
            Made::Block(id) => id,
            other => panic!("made {other:?}"),
        }
    }
}

fn unspecified(reply: Reply) -> Question {
    match reply {
        Reply::Unreadable(EngineError::Unspecified(question)) => question,
        other => panic!("expected an unreadable answer, got {other:?}"),
    }
}

// --- R110: header, text table, sections ------------------------------------------

#[test]
fn r110_a_message_is_a_header_a_text_table_and_sections_on_8_byte_lines() {
    let mut page = Page::new();
    let block = page.grid("Revenue", &[]);
    let set = |row| Operation::SetValue {
        at: page.cell(block, row, 0),
        value: Value::text("North"),
    };
    let request = Request::Apply(Transaction::new(vec![set(0), set(1), set(2)]));
    let bytes = write_request(&request, 42, page.engine.document().keys()).unwrap();
    assert_eq!(&bytes[0..3], b"GE2");
    assert_eq!(bytes[3], 1, "the version byte");
    assert_eq!(u16::from_le_bytes([bytes[4], bytes[5]]), MessageKind::Apply.number());
    assert_eq!(u16::from_le_bytes([bytes[6], bytes[7]]), 0, "no flags");
    assert_eq!(u32::from_le_bytes(bytes[8..12].try_into().unwrap()), 42);
    let length = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    assert_eq!(length, bytes.len() - HEADER);
    assert_eq!(bytes.len() % 8, 0);
    // "North" three times, and the key "data", each once in the text table.
    let (_, reader) = ByteReader::open(&bytes).unwrap();
    assert_eq!(reader.texts(), ["data", "North"]);
    assert_eq!(bytes.windows(5).filter(|w| w == b"North").count(), 1);
    // The first section's frame starts on an 8-byte line.
    let table = 4 + 4 * 3 + "dataNorth".len();
    let body = HEADER + table.div_ceil(8) * 8;
    assert_eq!(body % 8, 0);
    assert_eq!(bytes[body + 4], 0, "the part byte of a non-ask section");
    assert_eq!(&bytes[body + 5..body + 8], [0, 0, 0]);
}

#[test]
fn a_message_that_doesnt_read_answers_unspecified_with_its_request_id() {
    let mut page = Page::new();
    let good = write_request(&Request::Save(false), 9, page.engine.document().keys()).unwrap();
    let mut keys = page.engine.document().keys().clone();
    let read = |answer: Vec<u8>, keys: &mut crate::address::Keys| read_reply(&answer, keys).unwrap();
    for broken in [
        good[..10].to_vec(),
        [b"GE3".as_slice(), &good[3..]].concat(),
        [&good[..3], &[2u8][..], &good[4..]].concat(),
        [&good[..4], &[99u8, 0][..], &good[6..]].concat(),
        [&good[..], &[0u8; 8][..]].concat(),
    ] {
        // The id is kept when the header is whole and is ours.
        let short = broken.len() < HEADER || &broken[..3] != b"GE2";
        let answer = page.engine.answer(&broken);
        assert_eq!(u16::from_le_bytes([answer[4], answer[5]]), UNREADABLE);
        let (id, reply) = read(answer, &mut keys);
        assert_eq!(id, if short { 0 } else { 9 });
        assert_eq!(unspecified(reply), Question::Malformed);
    }
}

// --- R111: values and the reference shape ----------------------------------------------

#[test]
fn r111_every_value_kind_round_trips() {
    let mut keys = crate::address::Keys::default();
    let mut object = Object::new();
    object.set("x", Slot::new(Value::number(1.5))).unwrap();
    let mut table = Table::new(&["Name", "Qty"]).unwrap();
    table
        .push_row(vec![Slot::new(Value::text("a")), Slot::new(Value::number(2.0))])
        .unwrap();
    let mut array = Array::new(2, 2).unwrap();
    array.set(1, 0, Slot::new(Value::boolean(true))).unwrap();
    let values = [
        Value::Empty,
        Value::number(1250.0),
        Value::text("North"),
        Value::boolean(false),
        Value::Literal(Literal::Date(20_760.0)),
        Value::Literal(Literal::Time(34_200_000.0)),
        Value::Literal(Literal::DateTime(1.7e12)),
        Value::Literal(Literal::Duration(5_400_000.0)),
        Value::error_at(ErrorKind::Div0, &Address::block(BlockId(3))),
        Value::from(object),
        Value::from(List::from_slots([Slot::new(Value::number(1.0)), Slot::empty()]).unwrap()),
        Value::from(array),
        Value::from(table),
    ];
    for value in values {
        let mut w = ByteWriter::new();
        w.section(0, |w| write_value(w, &value, &keys).unwrap());
        let bytes = w.finish(1, 0).unwrap();
        let (_, mut body) = ByteReader::open(&bytes).unwrap();
        let (_, mut section) = body.section().unwrap().unwrap();
        let read = read_value(&mut section, &mut KeyTable::Grow(&mut keys)).unwrap();
        assert_eq!(format!("{read:?}"), format!("{value:?}"));
    }
}

#[test]
fn r111_a_grid_is_never_sent_whole_and_an_empty_one_only_as_a_blocks_data() {
    let keys = crate::address::Keys::default();
    let mut w = ByteWriter::new();
    assert_eq!(
        write_value(&mut w, &Value::from(Grid::new()), &keys),
        Err(EngineError::InvalidShape)
    );
    let mut page = Page::new();
    // As a block's `data`: a Grid block (the page's way to make one).
    let block = page.grid("Revenue", &[(0, 0, "1")]);
    assert!(matches!(
        page.engine
            .document()
            .block(block)
            .unwrap()
            .get("data")
            .and_then(Slot::value),
        Some(Value::Grid(_))
    ));
    // Anywhere else: `invalid_shape`.
    let other = page.engine.document_mut().keys.intern("other");
    let elsewhere = Request::Apply(Transaction::new(vec![Operation::SetProperty {
        at: Address::block(block).then(Step::Key(other)),
        slot: Slot::new(Grid::new().into()),
    }]));
    assert!(matches!(
        page.send(elsewhere),
        Reply::Unreadable(EngineError::InvalidShape)
    ));
    let named = Request::Apply(Transaction::new(vec![Operation::AddName {
        name: "Board".into(),
        content: Named::Value(Slot::new(Grid::new().into())),
    }]));
    assert!(matches!(page.send(named), Reply::Unreadable(EngineError::InvalidShape)));
    // A Grid with cells has no bytes at all.
    let mut full = Grid::new();
    full.set(0, 0, Slot::new(Value::number(1.0))).unwrap();
    let filled = Request::Apply(Transaction::new(vec![Operation::SetProperty {
        at: Address::block(block).then(Step::Key(page.data)),
        slot: Slot::new(full.into()),
    }]));
    assert_eq!(
        write_request(&filled, 1, page.engine.document().keys()).err(),
        Some(EngineError::InvalidShape)
    );
    // The kind byte for a Grid is write-only: no answer sends it.
    assert_eq!(kind::EMPTY_GRID, 13);
}

#[test]
fn r111_one_reference_shape_revenue_b3_to_c5() {
    // The page's example: Revenue!B3:C5 answers ok, grid region, block,
    // "data", cell row 3 column 2, to row 5 column 3, 3 × 2.
    let mut page = Page::new();
    let block = page.grid("Revenue", &[(2, 1, "1")]);
    let at = page.cell(block, 0, 0);
    let Ok(Answer::Resolve(resolved)) = page.ask(Asked::Resolve {
        text: "Revenue!B3:C5".into(),
        at,
    }) else {
        panic!("resolve");
    };
    assert_eq!(
        (resolved.status, resolved.points_at),
        (resolve::OK, resolve::GRID_REGION)
    );
    assert_eq!(resolved.shape, Some((page.cell(block, 2, 1), Some(Step::Cell(4, 2)))));
    assert_eq!((resolved.rows, resolved.columns), (3, 2));
}

// --- R112: questions -----------------------------------------------------------------

#[test]
fn r112_a_window_is_positions_and_lanes_for_the_filled_cells() {
    // The page's example: 12 cells on screen, 3 filled. North is 0, 1,250
    // is 1, the error is 11.
    let mut page = Page::new();
    let block = page.grid("Revenue", &[(0, 0, "North"), (0, 1, "1250"), (2, 3, "=1/0")]);
    let Ok(Answer::Window(window)) = page.ask(Asked::Window(WindowAsk {
        block,
        rows: (0, 2),
        columns: (0, 3),
        lanes: lane::ALL,
    })) else {
        panic!("window");
    };
    assert_eq!(window.positions, [0, 1, 11]);
    assert_eq!(
        window.values,
        [
            Drawn::Text("North".into()),
            Drawn::Number(1250.0),
            Drawn::Error(ErrorKind::Div0)
        ]
    );
    assert_eq!(window.flags.as_deref(), Some([0, 0, flag::FORMULA].as_slice()));
    assert_eq!(window.styles.as_deref(), Some([0, 0, 0].as_slice()));
    assert_eq!((window.rows, window.columns), (3, 4));
    // Only the lanes asked for come back.
    let Ok(Answer::Window(bare)) = page.ask(Asked::Window(WindowAsk {
        block,
        rows: (0, 2),
        columns: (0, 3),
        lanes: 0,
    })) else {
        panic!("window");
    };
    assert!(bare.styles.is_none() && bare.flags.is_none() && bare.validations.is_none());
}

#[test]
fn r112_every_request_gets_one_answer_with_its_id_and_nothing_is_pushed() {
    let mut page = Page::new();
    let block = page.grid("Revenue", &[(0, 0, "=TESTNOW()")]);
    for (id, request) in [
        (5, Request::RecalcVolatile),
        (6, Request::SetBudget(None)),
        (7, Request::Ask(vec![Asked::Outline])),
    ] {
        let kind = request.kind();
        let bytes = write_request(&request, id, page.engine.document().keys()).unwrap();
        let answer = page.engine.answer(&bytes);
        assert_eq!(u16::from_le_bytes([answer[4], answer[5]]), ANSWER | kind.number());
        assert_eq!(u32::from_le_bytes(answer[8..12].try_into().unwrap()), id);
    }
    // The engine has no way to send anything else: `answer` is the only way
    // out, and it answers the request it was given.
    let _ = block;
}

#[test]
fn r112_the_outline_lists_everything_but_cells() {
    let mut page = Page::new();
    let block = page.grid("Revenue", &[(3, 2, "1")]);
    let at = page.cell(block, 0, 0);
    page.apply(vec![
        Operation::AddSheet { name: "One".into() },
        Operation::AddName {
            name: "Rates".into(),
            content: Named::Reference(Reference::new(at.clone())),
        },
        Operation::AddStyle {
            look: LookParts {
                number_format: Some("0.00".into()),
                ..LookParts::default()
            },
        },
        Operation::AddComment {
            anchor: at.clone(),
            message: {
                let mut m = Object::new();
                for key in ["content", "person", "timestamp"] {
                    m.set(key, Slot::new(Value::text("x"))).unwrap();
                }
                m
            },
        },
    ]);
    let Ok(Answer::Outline(outline)) = page.ask(Asked::Outline) else {
        panic!("outline");
    };
    assert_eq!(outline.blocks.len(), 1);
    assert_eq!(outline.blocks[0].name.as_deref(), Some("Revenue"));
    assert_eq!((outline.blocks[0].rows, outline.blocks[0].columns), (4, 3));
    assert_eq!(outline.names[0].name, "Rates");
    assert!(matches!(&outline.names[0].reference, Some(Ok(r)) if r.target == at));
    assert_eq!(outline.sheets[0].name, "One");
    assert_eq!(outline.styles[0].number_format.as_deref(), Some("0.00"));
    assert!(matches!(&outline.comments[0].1, Ok(r) if r.target == at));
}

#[test]
fn the_outline_sends_each_comment_whole() {
    // Each comment goes as its anchor and its whole
    // Object, messages included, in the value kinds there are.
    let mut page = Page::new();
    let block = page.grid("Revenue", &[(0, 0, "1")]);
    let at = page.cell(block, 0, 0);
    let message = |content: &str| {
        let mut m = Object::new();
        m.set("content", Slot::new(Value::text(content))).unwrap();
        m.set("person", Slot::new(Value::text("Ada"))).unwrap();
        m.set("timestamp", Slot::new(Value::number(46000.5))).unwrap();
        m
    };
    page.apply(vec![Operation::AddComment {
        anchor: at.clone(),
        message: message("first"),
    }]);
    let (comment, _) = page.engine.document().comments().next().unwrap();
    page.apply(vec![Operation::AddMessage {
        comment,
        message: message("second"),
    }]);
    let Ok(Answer::Outline(outline)) = page.ask(Asked::Outline) else {
        panic!("outline");
    };
    let (id, anchor, object) = &outline.comments[0];
    assert_eq!(*id, comment);
    assert!(matches!(anchor, Ok(r) if r.target == at));
    let stored = page.engine.document().comments().next().unwrap().1.object().clone();
    assert_eq!(format!("{object:?}"), format!("{stored:?}"));
    let Some(Value::List(messages)) = object.get(crate::comments::MESSAGES).and_then(|slot| slot.value()) else {
        panic!("no messages: {object:?}");
    };
    assert_eq!(messages.len(), 2);
}

/// A slot holding a formula's text, as a message carries it.
pub(super) fn formula_text(text: &str) -> Slot {
    Slot {
        input: Input::Text(text.to_string()),
        style: None,
        validation: None,
    }
}

#[test]
fn a_formula_inside_a_value_goes_as_kind_14_and_its_text() {
    // Kind 14, a formula, whose payload is the text's
    // number in the text table.
    let mut object = Object::new();
    object.set("min", formula_text("=A1*2")).unwrap();
    let bytes = value_bytes(&Value::from(object));
    let mut expected = vec![kind::OBJECT];
    expected.extend(1u32.to_le_bytes()); // one key
    expected.extend(0u32.to_le_bytes()); // `min`, text 0
    expected.push(kind::FORMULA);
    expected.extend(1u32.to_le_bytes()); // `=A1*2`, text 1
    assert_eq!(bytes[..expected.len()], expected[..]);
    assert_eq!(kind::FORMULA, 14);
}

const RULE_TEXT: &str = "=revenue!A1*2";
const OWN_TEXT: &str = "=A1*2";

#[test]
fn apply_compiles_formulas_inside_values_and_answers_print_them_back() {
    let mut page = Page::new();
    let block = page.grid("Revenue", &[(0, 0, "4")]);
    // A validation object: stored in no block, so its cells name the block.
    let mut rule = Object::new();
    rule.set("allow", Slot::new(Value::text("whole"))).unwrap();
    rule.set("op", Slot::new(Value::text("less"))).unwrap();
    rule.set("value", formula_text(RULE_TEXT)).unwrap();
    // A property of the block: a bare cell is the block's own.
    let extra = page.engine.document_mut().keys.intern("extra");
    let mut inner = Object::new();
    inner.set("twice", formula_text(OWN_TEXT)).unwrap();
    page.apply(vec![
        Operation::AddValidation { object: rule },
        Operation::SetProperty {
            at: Address::block(block).then(Step::Key(extra)),
            slot: Slot::new(Value::from(inner)),
        },
    ]);
    // Stored compiled, never as text.
    let doc = page.engine.document();
    let Some(Value::Object(stored)) = doc.block(block).unwrap().get("extra").and_then(Slot::value) else {
        panic!("no extra");
    };
    assert!(stored.get("twice").unwrap().compiled().is_some());
    // Calculated like any formula.
    let Ok(Answer::Evaluate(crate::wire::answer::Evaluation { value, .. })) = page.ask(Asked::Evaluate {
        text: "=Revenue.extra.twice".into(),
        at: page.cell(block, 3, 3),
        overrides: Vec::new(),
    }) else {
        panic!("evaluate");
    };
    assert!(
        matches!(value, Value::Literal(Literal::Number(n)) if n == 8.0),
        "{value:?}"
    );
    // The outline prints the validation's formula back, tidied (R55).
    let Ok(Answer::Outline(outline)) = page.ask(Asked::Outline) else {
        panic!("outline");
    };
    let (_, object) = &outline.validations[0];
    assert!(matches!(&object.get("value").unwrap().input, Input::Text(text) if text == "=Revenue!A1*2"));
}

#[test]
fn a_formula_that_doesnt_compile_refuses_the_transaction() {
    let mut page = Page::new();
    page.grid("Revenue", &[]);
    let before = fingerprint(page.engine.document_mut());
    for (text, error) in [("=(", EngineError::InvalidFormula), ("A1", EngineError::InvalidFormula)] {
        let mut rule = Object::new();
        rule.set("custom", formula_text(text)).unwrap();
        let reply = page.send(Request::Apply(Transaction::new(vec![
            Operation::AddSheet { name: "Two".into() },
            Operation::AddValidation { object: rule },
        ])));
        assert!(matches!(reply, Reply::Apply(Err(e)) if e == error), "{text}: {reply:?}");
        assert_eq!(fingerprint(page.engine.document_mut()), before);
    }
}

#[test]
fn a_formula_is_a_slot_input_never_a_value_of_its_own() {
    // `set_value` carries a value: a formula there goes by `set_formula`.
    let mut page = Page::new();
    let block = page.grid("Revenue", &[]);
    let at = page.cell(block, 0, 0);
    let marker = "=MARKER";
    let mut bytes = write_request(
        &Request::Apply(Transaction::new(vec![Operation::SetValue {
            at,
            value: Value::text(marker),
        }])),
        3,
        page.engine.document().keys(),
    )
    .unwrap();
    // The value's kind byte sits just before the text's number.
    let place = bytes.iter().rposition(|&b| b == kind::TEXT).unwrap();
    bytes[place] = kind::FORMULA;
    let answer = page.engine.answer(&bytes);
    let mut keys = page.engine.document().keys().clone();
    let (_, reply) = read_reply(&answer, &mut keys).unwrap();
    assert!(
        matches!(reply, Reply::Unreadable(EngineError::InvalidShape)),
        "{reply:?}"
    );
}

#[test]
fn r112_cell_info_spans_count_utf16_units() {
    let mut page = Page::new();
    let block = page.grid("Revenue", &[(0, 0, "1"), (1, 0, "=\"ü😀\"&A1"), (2, 0, "=Nope+1")]);
    let Ok(Answer::CellInfo(info)) = page.ask(Asked::CellInfo(page.cell(block, 1, 0))) else {
        panic!("cell info");
    };
    assert_eq!(info.formula.as_deref(), Some("=\"ü😀\"&A1"));
    // = " ü 😀(two units) " & : the reference starts at 7.
    assert_eq!((info.references[0].start, info.references[0].end), (7, 9));
    assert_eq!(info.references[0].status, resolve::OK);
    let Ok(Answer::CellInfo(info)) = page.ask(Asked::CellInfo(page.cell(block, 2, 0))) else {
        panic!("cell info");
    };
    assert_eq!(info.references[0].status, resolve::NOT_BOUND);
    let error = info.error.expect("an error");
    assert_eq!(error.kind, ErrorKind::Name);
    assert_eq!(error.names, ["Nope"]);
}

#[test]
fn r112_resolve_answers_its_statuses() {
    let mut page = Page::new();
    let block = page.grid("Revenue", &[]);
    let at = page.cell(block, 0, 0);
    let status = |page: &mut Page, text: &str| match page.ask(Asked::Resolve {
        text: text.into(),
        at: at.clone(),
    }) {
        Ok(Answer::Resolve(resolved)) => (resolved.status, resolved.points_at),
        other => panic!("{other:?}"),
    };
    assert_eq!(status(&mut page, "1+"), (resolve::BAD_TEXT, resolve::NOTHING));
    assert_eq!(status(&mut page, "Later"), (resolve::NOT_BOUND, resolve::NOTHING));
    assert_eq!(status(&mut page, "Revenue"), (resolve::OK, resolve::BLOCK));
    assert_eq!(status(&mut page, "B2"), (resolve::OK, resolve::GRID_REGION));
}

#[test]
fn r112_evaluate_answers_one_value_and_saves_nothing() {
    let mut page = Page::new();
    let block = page.grid("Revenue", &[(0, 0, "North")]);
    let at = page.cell(block, 3, 3);
    let before = fingerprint(page.engine.document_mut());
    let Ok(Answer::Evaluate(crate::wire::answer::Evaluation { flags, value, .. })) = page.ask(Asked::Evaluate {
        text: "=A1&\"x\"&IFNOPE".into(),
        at: at.clone(),
        overrides: Vec::new(),
    }) else {
        panic!("evaluate");
    };
    assert_eq!(flags, 0);
    assert!(matches!(value, Value::Error(_)), "an unknown name reads #NAME?");
    let Ok(Answer::Evaluate(crate::wire::answer::Evaluation { value, .. })) = page.ask(Asked::Evaluate {
        text: "=A1&\"x\"".into(),
        at,
        overrides: Vec::new(),
    }) else {
        panic!("evaluate");
    };
    assert!(matches!(value, Value::Literal(Literal::Text(ref t)) if &**t == "Northx"));
    assert_eq!(fingerprint(page.engine.document_mut()), before, "nothing was saved");
}

#[test]
fn r112_find_searches_text_and_formula_text() {
    let mut page = Page::new();
    let block = page.grid("Revenue", &[(0, 0, "North"), (1, 0, "northern"), (2, 0, "=A1&\"\"")]);
    let find = |page: &mut Page, text: &str, options: u8| match page.ask(Asked::Find(FindAsk {
        text: text.into(),
        options,
        within: None,
    })) {
        Ok(Answer::Find(matches)) => matches,
        other => panic!("{other:?}"),
    };
    // A3's result is "North" too.
    assert_eq!(find(&mut page, "north", 0).len(), 3);
    assert_eq!(find(&mut page, "north", crate::wire::codes::find::MATCH_CASE).len(), 1);
    assert_eq!(find(&mut page, "north", crate::wire::codes::find::WHOLE).len(), 2);
    let formulas = find(&mut page, "A1", crate::wire::codes::find::FORMULAS);
    assert_eq!(formulas.len(), 1);
    assert_eq!(formulas[0].at, page.cell(block, 2, 0));
    assert_eq!((formulas[0].start, formulas[0].end), (1, 3));
}

// --- R112: writing ----------------------------------------------------------------------

#[test]
fn r112_undo_and_redo_carry_the_sealed_record_back() {
    let mut page = Page::new();
    let block = page.grid("Revenue", &[]);
    let before = fingerprint(page.engine.document_mut());
    let changes = page.apply(vec![Operation::SetValue {
        at: page.cell(block, 0, 0),
        value: Value::number(7.0),
    }]);
    assert!(changes.changed.blocks.contains(&block));
    let after = fingerprint(page.engine.document_mut());
    assert!(matches!(
        page.send(Request::Undo(changes.record.clone())),
        Reply::Undo(Ok(_))
    ));
    assert_eq!(fingerprint(page.engine.document_mut()), before);
    assert!(matches!(
        page.send(Request::Redo(changes.record.clone())),
        Reply::Redo(Ok(_))
    ));
    assert_eq!(fingerprint(page.engine.document_mut()), after);
}

#[test]
fn r104_a_sealed_record_that_was_cut_or_changed_answers_record_mismatch() {
    let mut page = Page::new();
    let block = page.grid("Revenue", &[]);
    let changes = page.apply(vec![Operation::SetValue {
        at: page.cell(block, 0, 0),
        value: Value::number(7.0),
    }]);
    let before = fingerprint(page.engine.document_mut());
    let mut changed = changes.record.clone();
    changed[3] ^= 1;
    let cut = changes.record[..changes.record.len() - 1].to_vec();
    for record in [changed, cut, Vec::new()] {
        assert!(matches!(
            page.send(Request::Undo(record)),
            Reply::Undo(Err(EngineError::RecordMismatch))
        ));
    }
    assert_eq!(fingerprint(page.engine.document_mut()), before);
}

#[test]
fn r186_a_paused_run_answers_timeout_and_the_change_still_follows() {
    let mut page = Page::new();
    let block = page.grid("Revenue", &[(0, 0, "1"), (1, 0, "=A1+1"), (2, 0, "=A2+1")]);
    assert!(matches!(
        page.send(Request::SetBudget(Some(0.0))),
        Reply::SetBudget(Ok(()))
    ));
    // One step a slice, so the cut repeats (the clock is read every few
    // thousand steps).
    page.engine.document_mut().calc.steps = Some(1);
    let changes = page.apply(vec![Operation::SetValue {
        at: page.cell(block, 0, 0),
        value: Value::number(10.0),
    }]);
    assert!(!changes.changed.done, "the status was `timeout`");
    assert!(!changes.record.is_empty(), "the record still follows");
    let Ok(Answer::Window(window)) = page.ask(Asked::Window(WindowAsk {
        block,
        rows: (0, 2),
        columns: (0, 0),
        lanes: lane::FLAGS,
    })) else {
        panic!("window");
    };
    assert_eq!(window.flags.unwrap()[2] & flag::STALE, flag::STALE);
}

#[test]
fn r199_save_and_open_go_over_the_wire() {
    let mut page = Page::new();
    let block = page.grid("Revenue", &[(0, 0, "North"), (1, 0, "=A1&\"!\"")]);
    let Reply::Save(Ok(saved)) = page.send(Request::Save(false)) else {
        panic!("save");
    };
    assert!(saved.bytes.starts_with(b"GRID"));
    assert_eq!(saved.left_out, 0);
    // A refused open changes nothing.
    assert!(matches!(
        page.send(Request::Open(vec![1, 2])),
        Reply::Open(Err(EngineError::NotAGridFile))
    ));
    let mut cut = saved.bytes.clone();
    cut.truncate(cut.len() - 3);
    assert!(matches!(
        page.send(Request::Open(cut)),
        Reply::Open(Err(EngineError::DamagedFile))
    ));
    let Reply::Open(Ok(info)) = page.send(Request::Open(saved.bytes.clone())) else {
        panic!("open");
    };
    assert_eq!(
        (info.major, info.minor, info.results, info.kept, info.at_risk),
        (0, 9, 0, 0, 0)
    );
    let Reply::Save(Ok(again)) = page.send(Request::Save(false)) else {
        panic!("save again");
    };
    assert_eq!(again.bytes, saved.bytes, "an unedited document saves to the same bytes");
    let at = page.cell(block, 0, 0);
    let value = page.engine.document().result(&at).unwrap().value;
    assert_eq!(format!("{value:?}"), format!("{:?}", Value::text("North")));
}

// --- R113: the debug printer ---------------------------------------------------------------

#[test]
fn r113_the_printer_prints_every_kind_of_message() {
    let mut page = Page::new();
    let block = page.grid("Revenue", &[(0, 0, "North")]);
    let at = page.cell(block, 0, 0);
    let record = page
        .apply(vec![Operation::SetValue {
            at: at.clone(),
            value: Value::number(1.0),
        }])
        .record;
    let questions = vec![
        Asked::Outline,
        Asked::Window(WindowAsk {
            block,
            rows: (0, 0),
            columns: (0, 0),
            lanes: lane::ALL,
        }),
        Asked::CellInfo(at.clone()),
        Asked::Resolve {
            text: "A1".into(),
            at: at.clone(),
        },
        Asked::Evaluate {
            text: "=A1".into(),
            at: at.clone(),
            overrides: Vec::new(),
        },
        Asked::Find(FindAsk {
            text: "N".into(),
            options: 0,
            within: None,
        }),
        Asked::Uses(ValidationId(1)),
        Asked::NamedStyleUses(NamedStyleId(1)),
    ];
    let requests = [
        Request::Ask(questions),
        Request::Apply(Transaction::new(vec![Operation::SetValue {
            at,
            value: Value::text("South"),
        }])),
        Request::Undo(record.clone()),
        Request::Redo(record),
        Request::Open(vec![0]),
        Request::Save(true),
        Request::SetBudget(Some(16.0)),
        Request::RecalcVolatile,
        Request::Continue,
        Request::KeepGoing,
        Request::Stop,
        Request::SetAccess(crate::Access::Editing),
    ];
    let mut kinds = Vec::new();
    for (id, request) in requests.into_iter().enumerate() {
        let kind = request.kind();
        kinds.push(kind);
        let bytes = write_request(&request, id as u32, page.engine.document().keys()).unwrap();
        let printed = print(&bytes);
        assert!(
            printed.starts_with(&format!("{} request #{id}", kind.model_name())),
            "{printed}"
        );
        let answer = page.engine.answer(&bytes);
        let printed = print(&answer);
        assert!(
            printed.starts_with(&format!("{} answer #{id}", kind.model_name())),
            "{printed}"
        );
        if kind == MessageKind::Ask {
            for question in QuestionKind::ALL {
                assert!(printed.contains(&format!("{question:?}")), "{question:?} in {printed}");
            }
            assert!(printed.contains("\"data\""), "keys print as their text: {printed}");
        }
    }
    assert_eq!(kinds, MessageKind::ALL);
    assert!(print(&page.engine.answer(b"nonsense")).starts_with("unreadable answer #0"));
    assert!(print(b"GE").starts_with("unreadable message"));
}

// --- Gate 7 -----------------------------------------------------------------------------

/// The body of a message holding one value in one section.
fn value_bytes(value: &Value) -> Vec<u8> {
    let keys = crate::address::Keys::default();
    let mut w = ByteWriter::new();
    w.section(0, |w| write_value(w, value, &keys).unwrap());
    let bytes = w.finish(1, 0).unwrap();
    // Header, the text table, the frame.
    let texts = u32::from_le_bytes(bytes[HEADER..HEADER + 4].try_into().unwrap()) as usize;
    let words = u32::from_le_bytes(
        bytes[HEADER + 4 + 4 * texts..HEADER + 8 + 4 * texts]
            .try_into()
            .unwrap(),
    ) as usize;
    bytes[crate::wire::bytes::line(HEADER + 8 + 4 * texts + words) + 8..].to_vec()
}

#[test]
fn r111_error_kinds_count_from_one_in_the_bytes() {
    // The page: `#NULL!` is 1, `#DIV/0!` 2; 0 is free (gate 7).
    assert_eq!(&value_bytes(&Value::error(ErrorKind::Null))[..3], [kind::ERROR, 1, 0]);
    assert_eq!(&value_bytes(&Value::error(ErrorKind::Div0))[..3], [kind::ERROR, 2, 0]);
    assert_eq!(crate::wire::codes::error_of(0), None);
    for (at, kind) in ErrorKind::ALL.iter().enumerate() {
        assert_eq!(crate::wire::codes::error_byte(*kind) as usize, at + 1);
    }
}

/// An apply message setting one cell to a number, with the number's bytes
/// written by hand.
fn set_number(page: &Page, at: &Address, n: f64) -> Vec<u8> {
    let marker = 1234.5;
    let mut bytes = write_request(
        &Request::Apply(Transaction::new(vec![Operation::SetValue {
            at: at.clone(),
            value: Value::number(marker),
        }])),
        3,
        page.engine.document().keys(),
    )
    .unwrap();
    let place = bytes.windows(8).position(|w| w == marker.to_le_bytes()).unwrap();
    bytes[place..place + 8].copy_from_slice(&n.to_le_bytes());
    bytes
}

#[test]
fn r60_a_number_that_isnt_finite_is_refused_and_minus_zero_is_zero() {
    let mut page = Page::new();
    let block = page.grid("Revenue", &[]);
    let at = page.cell(block, 0, 0);
    let before = fingerprint(page.engine.document_mut());
    for n in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let answer = page.engine.answer(&set_number(&page, &at, n));
        let mut keys = page.engine.document().keys().clone();
        let (_, reply) = read_reply(&answer, &mut keys).unwrap();
        assert!(
            matches!(reply, Reply::Unreadable(EngineError::InvalidShape)),
            "{n}: {reply:?}"
        );
    }
    assert_eq!(fingerprint(page.engine.document_mut()), before);
    page.engine.answer(&set_number(&page, &at, -0.0));
    let stored = page.engine.document().result(&at).unwrap().value;
    assert!(matches!(stored, Value::Literal(Literal::Number(n)) if n.to_bits() == 0.0f64.to_bits()));
}

#[test]
fn r111_generated_references_round_trip_exactly() {
    // Gate 7: every reference the parser
    // accepts comes back exactly. Whole lines and fields go open to the end,
    // a spill under byte 3, a span of one position under byte 4 with its
    // axes. Nothing answers `unspecified`; a reversed one is refused.
    use super::undo_fuzz::Random;
    let mut page = Page::new();
    let block = page.grid("Revenue", &[]);
    let grid = Address::block(block).then(Step::Key(page.data));
    let mut random = Random(77);
    let (mut exact, mut reversed, mut axes) = (0, 0, 0);
    for _ in 0..2_000 {
        let n = |random: &mut Random| random.below(6) as u32;
        let fixed = |a, b| Extent::Lines(Coord::Absolute(a), Coord::Absolute(b));
        // Every one/span mix on both axes, with spans of one often.
        let bracket = |random: &mut Random, one: bool| {
            let a = n(random);
            match (one, random.below(3)) {
                (true, _) => Bracket::One(a),
                (false, 0) => Bracket::Span(a, a),
                (false, _) => Bracket::Span(a, n(random)),
            }
        };
        let range = match random.below(12) {
            0 => RangePart::Cells {
                rows: fixed(n(&mut random), n(&mut random)),
                columns: fixed(n(&mut random), n(&mut random)),
            },
            1 => RangePart::Cells {
                rows: Extent::Whole,
                columns: fixed(n(&mut random), n(&mut random)),
            },
            7 => RangePart::Cells {
                rows: fixed(n(&mut random), n(&mut random)),
                columns: Extent::Whole,
            },
            8 => RangePart::Cells {
                rows: Extent::Whole,
                columns: Extent::Whole,
            },
            2 => RangePart::Items(n(&mut random), n(&mut random)),
            3 => match random.below(3) {
                0 => RangePart::Elements(bracket(&mut random, true), bracket(&mut random, false)),
                1 => RangePart::Elements(bracket(&mut random, false), bracket(&mut random, true)),
                _ => RangePart::Elements(bracket(&mut random, false), bracket(&mut random, false)),
            },
            4 => RangePart::Rows(FieldId(n(&mut random)), Some((n(&mut random), n(&mut random)))),
            5 => RangePart::Rows(FieldId(1), None),
            // R235, R236: a range and a list of fields.
            9 => RangePart::Fields(
                FieldId(1),
                FieldId(2 + n(&mut random)),
                Some((n(&mut random), n(&mut random))),
            ),
            10 => RangePart::List(
                crate::shared::Shared::new(vec![
                    (FieldId(n(&mut random)), FieldId(n(&mut random))),
                    (FieldId(n(&mut random)), FieldId(n(&mut random))),
                ]),
                None,
            ),
            11 => RangePart::List(
                crate::shared::Shared::new(vec![
                    (FieldId(n(&mut random)), FieldId(n(&mut random))),
                    (FieldId(n(&mut random)), FieldId(n(&mut random))),
                    (FieldId(n(&mut random)), FieldId(n(&mut random))),
                ]),
                Some((n(&mut random), n(&mut random))),
            ),
            _ => RangePart::Spill,
        };
        // A spill is of one cell.
        let target = match range {
            RangePart::Spill => grid.clone().then(Step::Cell(n(&mut random), n(&mut random))),
            _ => grid.clone(),
        };
        let reference = Reference {
            target,
            range: Some(range.clone()),
            deleted: false,
        };
        let request = Request::Apply(Transaction::new(vec![Operation::AddName {
            name: "Picked".into(),
            content: Named::Reference(reference.clone()),
        }]));
        let mut keys = page.engine.document().keys().clone();
        let bytes = write_request(&request, 1, &keys).unwrap_or_else(|e| panic!("{range:?}: {e:?}"));
        if matches!(range, RangePart::Elements(Bracket::Span(a, b), _) | RangePart::Elements(_, Bracket::Span(a, b)) if a == b)
        {
            axes += 1;
        }
        match crate::wire::request::read_request(&bytes, &mut keys) {
            Ok((_, Request::Apply(read))) => {
                let Operation::AddName {
                    content: Named::Reference(back),
                    ..
                } = &read.operations[0]
                else {
                    panic!("not an add_name");
                };
                assert_eq!(back, &reference);
                exact += 1;
            }
            Ok(other) => panic!("{other:?}"),
            Err(error) => {
                assert_eq!(error, EngineError::InvalidReference, "{range:?}");
                assert!(!crate::shift::ordered(&range));
                reversed += 1;
            }
        }
    }
    assert!(
        exact > 0 && reversed > 0 && axes > 0,
        "{exact} exact, {reversed} reversed, {axes} under byte 4"
    );
}

/// A stored reference's bytes, after the root and the block id.
fn reference_bytes(reference: &Reference, keys: &crate::address::Keys) -> Vec<u8> {
    let mut w = ByteWriter::new();
    w.section(0, |w| {
        crate::wire::references::write_reference(w, reference, keys).unwrap()
    });
    let bytes = w.finish(1, 0).unwrap();
    let texts = u32::from_le_bytes(bytes[HEADER..HEADER + 4].try_into().unwrap()) as usize;
    let words = u32::from_le_bytes(
        bytes[HEADER + 4 + 4 * texts..HEADER + 8 + 4 * texts]
            .try_into()
            .unwrap(),
    ) as usize;
    let body = crate::wire::bytes::line(HEADER + 8 + 4 * texts + words);
    // The frame, the root byte and the block's 8-byte id.
    bytes[body + 8 + 9..].to_vec()
}

#[test]
fn a_whole_line_or_field_goes_open_to_the_end() {
    // The range-end byte 2 is a whole line or field, open
    // to the end; a 0 part is the end of its line.
    let mut page = Page::new();
    let block = page.grid("Revenue", &[]);
    let keys = page.engine.document().keys().clone();
    let data = Address::block(block).then(Step::Key(page.data));
    let whole = |range| Reference {
        target: data.clone(),
        range: Some(range),
        deleted: false,
    };
    let le = |n: u32| n.to_le_bytes();
    let steps = |last: [u8; 9]| {
        let mut out = Vec::new();
        out.extend(le(2)); // two steps: the key `data`, then the first position
        out.push(crate::wire::codes::step::KEY);
        out.extend(le(0)); // `data`, text 0
        out.extend(last);
        out
    };
    let cell = |r: u32, c: u32| {
        let mut s = [crate::wire::codes::step::CELL, 0, 0, 0, 0, 0, 0, 0, 0];
        s[1..5].copy_from_slice(&le(r));
        s[5..9].copy_from_slice(&le(c));
        s
    };
    // `A:A`: from A1, open on rows, to column 1.
    let a_a = whole(RangePart::Cells {
        rows: Extent::Whole,
        columns: Extent::Lines(Coord::Absolute(0), Coord::Absolute(0)),
    });
    let mut expected = steps(cell(1, 1));
    expected.push(2);
    expected.extend(le(0));
    expected.extend(le(1));
    assert_eq!(reference_bytes(&a_a, &keys)[..expected.len()], expected[..]);
    // `2:3`: rows 2 to 3, open on columns.
    let rows = whole(RangePart::Cells {
        rows: Extent::Lines(Coord::Absolute(1), Coord::Absolute(2)),
        columns: Extent::Whole,
    });
    let mut expected = steps(cell(2, 1));
    expected.push(2);
    expected.extend(le(3));
    expected.extend(le(0));
    assert_eq!(reference_bytes(&rows, &keys)[..expected.len()], expected[..]);
    // `Orders[Name]`: the field's first row, open to its end.
    let field = whole(RangePart::Rows(FieldId(4), None));
    let mut first = [crate::wire::codes::step::FIELD, 0, 0, 0, 0, 0, 0, 0, 0];
    first[1..5].copy_from_slice(&le(4));
    first[5..9].copy_from_slice(&le(1));
    let mut expected = steps(first);
    expected.push(2);
    expected.extend(le(0));
    assert_eq!(reference_bytes(&field, &keys)[..expected.len()], expected[..]);
    // Each one comes back exactly through `apply`.
    for reference in [a_a, rows, field] {
        let request = Request::Apply(Transaction::new(vec![Operation::AddName {
            name: "Picked".into(),
            content: Named::Reference(reference.clone()),
        }]));
        let mut keys = keys.clone();
        let bytes = write_request(&request, 1, &keys).unwrap();
        let Ok((_, Request::Apply(read))) = crate::wire::request::read_request(&bytes, &mut keys) else {
            panic!("didn't read");
        };
        assert!(
            matches!(&read.operations[0], Operation::AddName { content: Named::Reference(back), .. } if *back == reference)
        );
    }
}

#[test]
fn an_open_end_must_start_at_the_first_line() {
    // Byte 2 with no 0 part, a 0 part under byte 1, an open item, or an open
    // end that doesn't start at line 1 don't read.
    let mut page = Page::new();
    let block = page.grid("Revenue", &[]);
    let keys = page.engine.document().keys().clone();
    let reference = Reference {
        target: Address::block(block).then(Step::Key(page.data)),
        range: Some(RangePart::Cells {
            rows: Extent::Whole,
            columns: Extent::Lines(Coord::Absolute(0), Coord::Absolute(0)),
        }),
        deleted: false,
    };
    let request = Request::Apply(Transaction::new(vec![Operation::AddName {
        name: "Picked".into(),
        content: Named::Reference(reference),
    }]));
    let good = write_request(&request, 1, &keys).unwrap();
    // The first position (row 1, column 1), byte 2, then row 0 and column 1.
    let mut tail = Vec::new();
    for n in [1u32, 1] {
        tail.extend(n.to_le_bytes());
    }
    tail.push(2);
    for n in [0u32, 1] {
        tail.extend(n.to_le_bytes());
    }
    let at = good.windows(tail.len()).position(|w| w == tail).unwrap();
    let broken = |change: &dyn Fn(&mut Vec<u8>)| {
        let mut bytes = good.clone();
        change(&mut bytes);
        crate::wire::request::read_request(&bytes, &mut keys.clone()).map(|_| ())
    };
    assert!(broken(&|_| ()).is_ok());
    // Byte 2 with no open part.
    assert!(broken(&|b| b[at + 9..at + 13].copy_from_slice(&3u32.to_le_bytes())).is_err());
    // A 0 part under byte 1.
    assert!(broken(&|b| b[at + 8] = 1).is_err());
    // Open rows that start at row 2.
    assert!(broken(&|b| b[at..at + 4].copy_from_slice(&2u32.to_le_bytes())).is_err());
}

#[test]
fn gate7_a_reversed_range_is_refused_in_apply_too() {
    let mut page = Page::new();
    let block = page.grid("Revenue", &[]);
    let reference = Reference {
        target: Address::block(block).then(Step::Key(page.data)),
        range: Some(RangePart::Cells {
            rows: Extent::Lines(Coord::Absolute(8), Coord::Absolute(1)),
            columns: Extent::Lines(Coord::Absolute(0), Coord::Absolute(0)),
        }),
        deleted: false,
    };
    let functions = functions();
    let refused = page.engine.document_mut().apply(
        Transaction::new(vec![Operation::AddName {
            name: "Backwards".into(),
            content: Named::Reference(reference),
        }]),
        &functions,
    );
    assert_eq!(refused.err(), Some(EngineError::InvalidReference));
}

#[test]
fn r40_only_apply_gives_keys_ids_and_questions_leave_the_key_table_as_it_was() {
    let mut page = Page::new();
    let block = page.grid("Revenue", &[(0, 0, "North")]);
    let kept = format!("{:?}", page.engine.document().keys());
    let at = page.cell(block, 0, 0);
    // An address with a key the document doesn't have: simply missing.
    let mut stranger = crate::address::Keys::default();
    let unknown = stranger.intern("nowhere");
    let missing = Address::block(block).then(Step::Key(unknown));
    let bytes = write_request(
        &Request::Ask(vec![
            Asked::CellInfo(missing.clone()),
            Asked::Resolve {
                text: "Revenue.nope".into(),
                at: at.clone(),
            },
            Asked::Evaluate {
                text: "=Revenue.other+1".into(),
                at: at.clone(),
                overrides: Vec::new(),
            },
            Asked::Find(FindAsk {
                text: "north".into(),
                options: 0,
                within: Some(missing.clone()),
            }),
        ]),
        1,
        &stranger,
    )
    .unwrap();
    page.engine.answer(&bytes);
    assert_eq!(
        format!("{:?}", page.engine.document().keys()),
        kept,
        "a question added keys"
    );
    // A refused apply, and an unreadable one, leave it too.
    let refused = write_request(
        &Request::Apply(Transaction::new(vec![Operation::SetValue {
            at: Address::block(BlockId(99)).then(Step::Key(unknown)),
            value: Value::number(1.0),
        }])),
        2,
        &stranger,
    )
    .unwrap();
    let answer = page.engine.answer(&refused);
    let mut keys = page.engine.document().keys().clone();
    assert!(matches!(
        read_reply(&answer, &mut keys).unwrap().1,
        Reply::Apply(Err(_))
    ));
    let mut cut = refused.clone();
    cut.truncate(cut.len() - 8);
    page.engine.answer(&cut);
    assert_eq!(
        format!("{:?}", page.engine.document().keys()),
        kept,
        "a refused apply added keys"
    );
}

#[test]
fn r110_an_unreadable_message_answers_the_status_that_fits() {
    let mut page = Page::new();
    let block = page.grid("Revenue", &[]);
    let at = page.cell(block, 0, 0);
    let mut keys = page.engine.document().keys().clone();
    let status = |page: &mut Page, bytes: &[u8], keys: &mut crate::address::Keys| match read_reply(
        &page.engine.answer(bytes),
        keys,
    )
    .unwrap()
    .1
    {
        Reply::Unreadable(error) => error,
        other => panic!("{other:?}"),
    };
    let nan = set_number(&page, &at, f64::NAN);
    assert_eq!(status(&mut page, &nan, &mut keys), EngineError::InvalidShape);
    let budget = write_request(&Request::SetBudget(Some(-1.0)), 4, &keys).unwrap();
    assert_eq!(status(&mut page, &budget, &mut keys), EngineError::OutOfRange);
    // Written past the depth limit by hand: the engine never builds one.
    let mut w = ByteWriter::new();
    w.section(0, |w| {
        w.count(1);
        w.u8(crate::wire::codes::operation_byte(CommandKind::SetValue));
        crate::wire::references::write_address(w, Some(&at), &keys);
        for _ in 0..70 {
            w.u8(kind::LIST);
            w.count(1);
        }
        w.u8(kind::NUMBER);
        w.f64(1.0);
    });
    let bytes = w.finish(MessageKind::Apply.number(), 5).unwrap();
    assert_eq!(status(&mut page, &bytes, &mut keys), EngineError::TooDeep);
    assert_eq!(
        status(&mut page, b"GE2", &mut keys),
        EngineError::Unspecified(Question::Malformed)
    );
}

#[test]
fn gate7_a_count_past_4_bytes_fails_the_message() {
    let mut w = ByteWriter::new();
    w.section(0, |w| w.count(usize::MAX));
    assert_eq!(w.finish(1, 0).err(), Some(EngineError::OutOfRange));
}

#[test]
fn gate7_a_window_covers_at_most_1048576_cells() {
    let mut page = Page::new();
    let block = page.grid("Revenue", &[]);
    let window = |page: &mut Page, rows: u32, columns: u32| {
        page.ask(Asked::Window(WindowAsk {
            block,
            rows: (0, rows - 1),
            columns: (0, columns - 1),
            lanes: 0,
        }))
    };
    assert!(window(&mut page, 1024, 1024).is_ok());
    assert_eq!(window(&mut page, 1025, 1024).err(), Some(EngineError::OutOfRange));
}

#[test]
fn a_spill_goes_as_its_cell_and_range_end_3() {
    // `B3#` is the steps to B3, then 3, with no
    // last position.
    let mut page = Page::new();
    let block = page.grid("Revenue", &[]);
    let keys = page.engine.document().keys().clone();
    let spill = Reference {
        target: page.cell(block, 2, 1),
        range: Some(RangePart::Spill),
        deleted: false,
    };
    let mut expected = Vec::new();
    expected.extend(2u32.to_le_bytes()); // two steps: `data`, then B3
    expected.push(crate::wire::codes::step::KEY);
    expected.extend(0u32.to_le_bytes());
    expected.push(crate::wire::codes::step::CELL);
    expected.extend(3u32.to_le_bytes());
    expected.extend(2u32.to_le_bytes());
    expected.push(3);
    assert_eq!(reference_bytes(&spill, &keys)[..expected.len()], expected[..]);
    let back = round_trip_name(&keys, &spill);
    assert_eq!(back, spill);
}

#[test]
fn a_span_of_one_position_goes_under_range_end_4_with_its_axes() {
    // Byte 1 reads equal ends as one position;
    // byte 4, then an axes byte (1 rows one, 2 columns one), keeps a span a
    // span. Byte 4 is written only when byte 1 would read back differently.
    let mut page = Page::new();
    let block = page.grid("Revenue", &[]);
    let keys = page.engine.document().keys().clone();
    let prices = Address::block(block).then(Step::Key(page.data));
    let elements = |rows, columns| Reference {
        target: prices.clone(),
        range: Some(RangePart::Elements(rows, columns)),
        deleted: false,
    };
    let end_of = |reference: &Reference| {
        let bytes = reference_bytes(reference, &keys);
        // Two steps: the key (5 bytes) and the first element (9 bytes).
        let at = 4 + 5 + 9;
        (bytes[at], bytes[at + 1])
    };
    // `Prices[2][1:3]`: byte 1, as before.
    let today = elements(Bracket::One(1), Bracket::Span(0, 2));
    assert_eq!(end_of(&today).0, 1);
    // `Prices[2:2][1:3]`: byte 4, both spans.
    let both = elements(Bracket::Span(1, 1), Bracket::Span(0, 2));
    assert_eq!(end_of(&both), (4, 0));
    // `Prices[2:2][3]`: byte 4, columns one position.
    let mixed = elements(Bracket::Span(1, 1), Bracket::One(2));
    assert_eq!(end_of(&mixed), (4, crate::wire::references::axes::COLUMNS_ONE));
    for reference in [today, both, mixed] {
        assert_eq!(round_trip_name(&keys, &reference), reference);
    }
}

/// A named reference written into an `apply` and read back.
fn round_trip_name(keys: &crate::address::Keys, reference: &Reference) -> Reference {
    let request = Request::Apply(Transaction::new(vec![Operation::AddName {
        name: "Picked".into(),
        content: Named::Reference(reference.clone()),
    }]));
    let mut keys = keys.clone();
    let bytes = write_request(&request, 1, &keys).unwrap();
    let Ok((_, Request::Apply(read))) = crate::wire::request::read_request(&bytes, &mut keys) else {
        panic!("didn't read");
    };
    let Operation::AddName {
        content: Named::Reference(back),
        ..
    } = &read.operations[0]
    else {
        panic!("not an add_name");
    };
    back.clone()
}

#[test]
fn a_validation_formula_from_the_wire_is_measured_from_the_checked_cell() {
    // A validation object's formula is written as
    // if the checked cell were A1, and a bare cell means that cell's own
    // block, so `=A1>0` checks each cell itself.
    let mut page = Page::new();
    let block = page.grid("Revenue", &[(0, 2, "3"), (1, 2, "-3")]);
    let mut rule = Object::new();
    rule.set("allow", Slot::new(Value::text("custom"))).unwrap();
    rule.set("custom", formula_text("=A1>0")).unwrap();
    let changes = page.apply(vec![Operation::AddValidation { object: rule }]);
    let Some(Made::Validation(id)) = changes.made.first().copied() else {
        panic!("no validation made");
    };
    let (c1, c2) = (page.cell(block, 0, 2), page.cell(block, 1, 2));
    page.apply(vec![
        Operation::SetValidation {
            at: c1.clone(),
            validation: Some(id),
        },
        Operation::SetValidation {
            at: c2.clone(),
            validation: Some(id),
        },
    ]);
    let doc = page.engine.document_mut();
    assert_eq!(doc.check(&c1).unwrap().unwrap().passes, Some(true));
    assert_eq!(doc.check(&c2).unwrap().unwrap().passes, Some(false));
    // The outline prints it back as written, for A1.
    let Ok(Answer::Outline(outline)) = page.ask(Asked::Outline) else {
        panic!("outline");
    };
    let (_, object) = &outline.validations[0];
    assert!(matches!(&object.get("custom").unwrap().input, Input::Text(text) if text == "=A1>0"));
}

#[test]
fn a_named_value_names_its_block() {
    // A named value is stored in no block and checked against no cell, so
    // a bare cell doesn't compile there; `Revenue!A1` does.
    let mut page = Page::new();
    page.grid("Revenue", &[(0, 0, "4")]);
    let name = |text: &str| {
        Request::Apply(Transaction::new(vec![Operation::AddName {
            name: "Rule".into(),
            content: Named::Value(formula_text(text)),
        }]))
    };
    assert!(matches!(
        page.send(name("=A1*2")),
        Reply::Apply(Err(EngineError::InvalidReference))
    ));
    assert!(matches!(page.send(name("=Revenue!A1*2")), Reply::Apply(Ok(_))));
}

/// R111, R199: a slot inside a value travels without a style or a
/// validation of its own, so no look can hold one, and a file's looks can be
/// read before its validations.
#[test]
fn r111_a_look_holds_no_validation_of_its_own() {
    let mut page = Page::new();
    let mut rule = Object::new();
    rule.set("criteria", Slot::new(Value::text("number"))).unwrap();
    page.apply(vec![Operation::AddValidation { object: rule }]);
    let mut fill = Object::new();
    let slot = Slot {
        validation: Some(ValidationId(1)),
        ..Slot::new(Value::text("#FF0000"))
    };
    fill.set("color", slot).unwrap();
    page.apply(vec![Operation::AddStyle {
        look: LookParts {
            fill: Some(fill),
            ..LookParts::default()
        },
    }]);
    let styles = page.engine.document().styles();
    let fill = styles.look(StyleId(1)).unwrap().fill.unwrap();
    let fill = styles.part(crate::styles::PartKind::Fill, fill).unwrap();
    assert_eq!(fill.get("color").unwrap().validation, None);
}

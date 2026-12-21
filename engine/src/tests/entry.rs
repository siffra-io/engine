//! Step 10a: the wasm entry. A request fed through the exported calls gives
//! the same bytes as calling the engine directly.

use crate::document::DATA;
use crate::entry::{alloc, dealloc, engine_answer, engine_free, engine_new};
use crate::shapes::shaped;
use crate::wire::reply::read_reply;
use crate::wire::request::write_request;
use crate::*;

fn clock() -> f64 {
    0.0
}

/// Sends `request` through the exported calls, the way the page does.
fn through_entry(engine: *mut Engine, request: &[u8]) -> Vec<u8> {
    let at = alloc(request.len());
    // SAFETY: `alloc` gave `request.len()` writable bytes.
    unsafe { std::ptr::copy_nonoverlapping(request.as_ptr(), at, request.len()) };
    let mut length = 0u32;
    // SAFETY: a live handle, the bytes just written, and 4 writable bytes.
    let answer = unsafe { engine_answer(engine, at, request.len(), &mut length) };
    // SAFETY: the answer holds `length` bytes.
    let bytes = unsafe { std::slice::from_raw_parts(answer, length as usize) }.to_vec();
    // SAFETY: each is handed back once, with its own length.
    unsafe {
        dealloc(answer, length as usize);
        dealloc(at, request.len());
    }
    bytes
}

#[test]
fn step_10a_the_entry_answers_the_same_bytes_as_the_engine() {
    let entry = engine_new();
    let mut direct = Engine::new(shaped(), clock);
    let mut writer = Engine::new(shaped(), clock);
    let data = writer.document_mut().keys.intern(DATA);
    let block = BlockId::made_by(0);
    let cell = |row, column| {
        Address::block(block)
            .then(Step::Key(data))
            .then(Step::Cell(row, column))
    };
    let made = BlockId(0);
    let made_cell = |row, column| Address::block(made).then(Step::Key(data)).then(Step::Cell(row, column));
    let requests = [
        Request::Apply(Transaction::new(vec![
            Operation::AddBlock,
            Operation::SetProperty {
                at: Address::block(block).then(Step::Key(data)),
                slot: Slot::new(Grid::new().into()),
            },
            Operation::RenameBlock {
                block,
                name: "Sheet".to_string(),
            },
            Operation::SetValue {
                at: cell(1, 1),
                value: Value::number(4.0),
            },
            Operation::SetFormula {
                at: cell(1, 2),
                text: "=SUM(A1,9)".to_string(),
            },
            Operation::SetFormula {
                at: cell(2, 1),
                text: "=SPILL({1,2;3,4})".to_string(),
            },
        ])),
        Request::Ask(vec![
            Asked::Outline,
            Asked::Window(WindowAsk {
                block: made,
                rows: (1, 4),
                columns: (1, 4),
                lanes: 0,
            }),
            Asked::CellInfo(made_cell(1, 2)),
        ]),
        Request::Ask(vec![Asked::Evaluate {
            text: "=ROUND(A1,2)".to_string(),
            at: made_cell(5, 5),
            overrides: Vec::new(),
        }]),
        Request::Save(false),
    ];
    let mut answers = 0;
    for (id, request) in requests.iter().enumerate() {
        let bytes = write_request(request, id as u32 + 1, writer.document().keys()).expect("writes");
        let via_entry = through_entry(entry, &bytes);
        assert_eq!(via_entry, direct.answer(&bytes), "request {}", id + 1);
        assert!(via_entry.starts_with(b"GE2"));
        let mut keys = direct.document().keys().clone();
        let (_, reply) = read_reply(&via_entry, &mut keys).expect("the answer reads");
        match reply {
            Reply::Apply(Ok(changes)) => assert!(
                matches!(changes.made[0], Made::Block(id) if id == made),
                "{:?}",
                changes.made
            ),
            Reply::Ask(told) => assert!(told.iter().all(|(_, told)| told.is_ok()), "{told:?}"),
            Reply::Save(Ok(saved)) => assert!(saved.bytes.starts_with(b"GRID")),
            other => panic!("request {}: {other:?}", id + 1),
        }
        answers += 1;
    }
    // A message that doesn't read, and an empty one, answer alike too.
    for bytes in [&b"not a message"[..], &[][..]] {
        assert_eq!(through_entry(entry, bytes), direct.answer(bytes));
    }
    assert_eq!(answers, requests.len());
    // SAFETY: the handle from `engine_new`, freed once.
    unsafe { engine_free(entry) };
}

#[test]
fn step_10a_a_null_handle_or_length_pointer_answers_null() {
    let request = write_request(&Request::Save(false), 1, Document::new().keys()).expect("writes");
    let mut length = 7u32;
    // SAFETY: a null handle is checked before anything is read.
    let answer = unsafe { engine_answer(std::ptr::null_mut(), request.as_ptr(), request.len(), &mut length) };
    assert!(answer.is_null());
    assert_eq!(length, 0);
    let entry = engine_new();
    // SAFETY: a live handle and a null length pointer, which is checked first.
    let answer = unsafe { engine_answer(entry, request.as_ptr(), request.len(), std::ptr::null_mut()) };
    assert!(answer.is_null());
    // SAFETY: the handle from `engine_new`, freed once.
    unsafe { engine_free(entry) };
}

#[test]
fn r110_an_answer_too_long_for_its_length_answers_out_of_range() {
    let mut engine = Engine::new(shaped(), clock);
    let request = write_request(&Request::Ask(vec![Asked::Outline]), 3, engine.document().keys()).expect("writes");
    let whole = engine.answer(&request);
    let (_, reply) = read_reply(&whole, &mut engine.document().keys().clone()).expect("reads");
    // The same answer, allowed one byte less than it needs.
    let cut = engine.written(&reply, 3, whole.len() - 1);
    let (id, reply) = read_reply(&cut, &mut engine.document().keys().clone()).expect("reads");
    assert_eq!(id, 3);
    match reply {
        Reply::Ask(told) => assert!(matches!(told[..], [(_, Err(EngineError::OutOfRange))]), "{told:?}"),
        other => panic!("{other:?}"),
    }
}

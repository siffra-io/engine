//! R207: the optional context is typed, atomic and never attached to a resume.
use super::formula_clock::{context, contextual, value};
use super::wire::Page;
use crate::wire::reply::read_reply;
use crate::wire::request::{read_request, write_request};
use crate::*;

#[test]
fn r207_old_requests_are_byte_identical_and_context_round_trips_without_new_tags() {
    let keys = Keys::default();
    let old = write_request(&Request::RecalcVolatile, 7, &keys).unwrap();
    // Original header, empty text table, and empty part 0, all inside the crate.
    assert_eq!(
        old.as_slice(),
        b"GE2\x01\x08\0\0\0\x07\0\0\0\x10\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0"
    );
    let supplied = RecalcContext {
        utc_millis: -1.0,
        offset_minutes: -720,
        seed: u64::MAX,
    };
    let request = Request::WithContext {
        context: supplied,
        request: Box::new(Request::RecalcVolatile),
    };
    let bytes = write_request(&request, 7, &keys).unwrap();
    assert_eq!(bytes.len(), old.len() + 32);
    assert_eq!(&bytes[4..12], &old[4..12]);
    let (id, read) = read_request(&bytes, &mut Keys::default()).unwrap();
    assert_eq!(id, 7);
    let Request::WithContext { context, request } = read else {
        panic!()
    };
    assert_eq!(context, supplied);
    assert!(matches!(*request, Request::RecalcVolatile));
}

#[test]
fn r207_malformed_contexts_are_refused_without_changing_the_document_or_clock() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let block = p.grid("Sheet", &[(0, 0, "=NOW()"), (0, 1, "=RAND()")]);
    contextual(&mut p, Request::RecalcVolatile, context(1));
    let at = p.cell(block, 0, 0);
    let before = value(&p, &at);
    let good = write_request(
        &Request::WithContext {
            context: context(2),
            request: Box::new(Request::RecalcVolatile),
        },
        82,
        p.engine.document().keys(),
    )
    .unwrap();
    for bad in [f64::NAN, f64::INFINITY, 0.5, 2_932_897.0 * 86_400_000.0] {
        let mut bytes = good.clone();
        let start = bytes.len() - 24;
        bytes[start..start + 8].copy_from_slice(&bad.to_le_bytes());
        let reply = p.engine.answer(&bytes);
        let (_, reply) = read_reply(&reply, &mut Keys::default()).unwrap();
        assert!(matches!(reply, Reply::Unreadable(EngineError::OutOfRange)), "{reply:?}");
        assert_eq!(p.engine.document().calc.context, Some(context(1)));
        assert!(crate::same::same_value(&before, &value(&p, &at)));
    }
    let invalid_local = RecalcContext {
        utc_millis: -719_162.0 * 86_400_000.0,
        offset_minutes: -1,
        seed: 0,
    };
    assert!(matches!(
        write_request(
            &Request::WithContext {
                context: invalid_local,
                request: Box::new(Request::RecalcVolatile),
            },
            1,
            &Keys::default()
        ),
        Err(EngineError::OutOfRange)
    ));
}

#[test]
fn r207_context_is_refused_on_queries_resumes_and_nested_wrappers() {
    for request in [
        Request::Ask(Vec::new()),
        Request::Continue,
        Request::KeepGoing,
        Request::Stop,
        Request::WithContext {
            context: context(1),
            request: Box::new(Request::RecalcVolatile),
        },
    ] {
        let wrapped = Request::WithContext {
            context: context(2),
            request: Box::new(request),
        };
        assert!(write_request(&wrapped, 1, &Keys::default()).is_err());
        let mut engine = Engine::new(crate::shapes::shaped(), || 0.0);
        assert!(matches!(engine.reply(wrapped), Reply::Unreadable(_)));
    }
}

#[test]
fn r207_an_unreadable_undo_record_does_not_leave_a_queued_context() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let block = p.grid("Sheet", &[(0, 0, "=RAND()")]);
    contextual(&mut p, Request::RecalcVolatile, context(1));
    let at = p.cell(block, 0, 0);
    let before = value(&p, &at);
    assert!(matches!(
        contextual(&mut p, Request::Undo(Vec::new()), context(2)),
        Reply::Undo(Err(_))
    ));
    assert_eq!(p.engine.document().calc.context, Some(context(1)));
    assert_eq!(p.engine.document().calc.next_context, None);
    assert!(crate::same::same_value(&before, &value(&p, &at)));
}

#[test]
fn r207_a_bad_context_after_transaction_decoding_rolls_back_new_key_ids() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let block = p.grid("Sheet", &[(0, 0, "=RAND()")]);
    contextual(&mut p, Request::RecalcVolatile, context(1));
    let mut authored = p.engine.document().keys().clone();
    let new_key = authored.intern("rejected_context_property");
    let request = Request::WithContext {
        context: context(2),
        request: Box::new(Request::Apply(Transaction::new(vec![Operation::SetProperty {
            at: Address::block(block).then(Step::Key(new_key)),
            slot: Slot::new(Value::number(9.0)),
        }]))),
    };
    let mut bytes = write_request(&request, 83, &authored).unwrap();
    let start = bytes.len() - 24;
    bytes[start..start + 8].copy_from_slice(&f64::NAN.to_le_bytes());
    let reply = p.engine.answer(&bytes);
    let (_, reply) = read_reply(&reply, &mut Keys::default()).unwrap();
    assert!(matches!(reply, Reply::Unreadable(EngineError::OutOfRange)));
    assert_eq!(p.engine.document().keys().id("rejected_context_property"), None);
    assert_eq!(p.engine.document().calc.context, Some(context(1)));
}

//! A native caller supplies exactly the same pure inputs as the app.
use siffra_engine::wire::reply::read_reply;
use siffra_engine::wire::request::write_request;
use siffra_engine::{Engine, Functions, Keys, RecalcContext, Reply, Request};

#[test]
fn native_clock_context_uses_the_existing_recalculation_command_and_reply() {
    let context = RecalcContext {
        utc_millis: -1.0,
        offset_minutes: 60,
        seed: 0x0123_4567_89ab_cdef,
    };
    let bytes = write_request(
        &Request::WithContext {
            context,
            request: Box::new(Request::RecalcVolatile),
        },
        77,
        &Keys::default(),
    )
    .unwrap();
    // Header + empty text table + original empty command + part 1.
    assert_eq!(bytes.len(), 64);
    assert_eq!(&bytes[32..40], &[20, 0, 0, 0, 1, 0, 0, 0]);
    assert_eq!(&bytes[40..48], &(-1.0_f64).to_le_bytes());
    assert_eq!(&bytes[48..52], &60_i32.to_le_bytes());
    assert_eq!(&bytes[52..60], &0x0123_4567_89ab_cdef_u64.to_le_bytes());
    let mut engine = Engine::new(Functions::new(), || 0.0);
    let (id, reply) = read_reply(&engine.answer(&bytes), &mut Keys::default()).unwrap();
    assert_eq!(id, 77);
    assert!(matches!(reply, Reply::RecalcVolatile(Ok(changed)) if changed.done));
}

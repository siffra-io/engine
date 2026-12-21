//! R221: a native caller says who is asking exactly as the app does.
use siffra_engine::wire::reply::read_reply;
use siffra_engine::wire::request::write_request;
use siffra_engine::{Access, Engine, Functions, Keys, Reply, Request};

#[test]
fn set_access_is_message_12_and_carries_one_byte() {
    let mut engine = Engine::new(Functions::new(), || 0.0);
    assert_eq!(engine.document().access(), Access::Owner);
    for (access, byte) in [(Access::Other, 0), (Access::Owner, 1), (Access::Editing, 2)] {
        assert_eq!((access.byte(), Access::from_byte(byte)), (byte, Some(access)));
        let bytes = write_request(&Request::SetAccess(access), 5, &Keys::default()).unwrap();
        let (id, reply) = read_reply(&engine.answer(&bytes), &mut Keys::default()).unwrap();
        assert_eq!(id, 5);
        assert!(matches!(reply, Reply::SetAccess(Ok(()))));
        assert_eq!(engine.document().access(), access);
    }
    assert_eq!(Access::from_byte(3), None);
}

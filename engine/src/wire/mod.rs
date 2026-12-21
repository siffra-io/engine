//! The engine's language (R110-R113). Every message between the app
//! and the engine is bytes: a 16-byte header, a text table, then 8-byte
//! aligned sections. The app asks; the engine answers each request once, with
//! the same request id, and never sends anything unasked.

pub(crate) mod answer;
pub(crate) mod bytes;
pub(crate) mod changes;
pub mod codes;
pub(crate) mod engine;

pub(crate) mod ops;
pub(crate) mod ops_read;
pub(crate) mod outline;
pub(crate) mod print;
pub(crate) mod question_find;
pub(crate) mod question_resolve;
pub(crate) mod question_trace;
pub(crate) mod question_uses;
pub(crate) mod questions;

pub(crate) mod recalc_context;
pub(crate) mod references;
pub mod reply;
pub mod request;
pub(crate) mod seal;
pub(crate) mod seal_formulas;
pub(crate) mod seal_values;
pub(crate) mod unseal;
pub(crate) mod unseal_formulas;
pub(crate) mod unseal_values;
pub(crate) mod values;
pub(crate) mod window;

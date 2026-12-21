//! IFERROR replaces any formula Error with the fallback.

use super::error_handler::replace_error;
use crate::error::EngineError;
use crate::eval::Call;
use crate::value::Value;

pub(crate) fn iferror(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    replace_error(call, |_| true)
}

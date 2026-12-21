//! IFNA replaces only #N/A with the fallback.

use super::error_handler::replace_error;
use crate::error::EngineError;
use crate::eval::Call;
use crate::kinds::ErrorKind;
use crate::value::Value;

pub(crate) fn ifna(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    replace_error(call, |kind| kind == ErrorKind::NotAvailable)
}

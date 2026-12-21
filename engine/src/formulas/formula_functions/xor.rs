//! XOR is TRUE when an odd number of strict conditions are TRUE.

use super::logical::reduce;
use crate::error::EngineError;
use crate::eval::Call;
use crate::value::Value;

pub(crate) fn xor(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    reduce(call, |left, right| left ^ right)
}

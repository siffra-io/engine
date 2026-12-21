//! AND is TRUE when every condition is TRUE.

use super::logical::reduce;
use crate::error::EngineError;
use crate::eval::Call;
use crate::value::Value;

pub(crate) fn and(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    reduce(call, |left, right| left && right)
}

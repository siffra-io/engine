//! R207: optional part 1 after an existing recalculation command's part 0.
use super::bytes::{ByteReader, ByteWriter};
use crate::{EngineError, RecalcContext};

pub(crate) fn write(writer: &mut ByteWriter, context: RecalcContext) {
    writer.section(1, |writer| {
        writer.f64(context.utc_millis);
        writer.i32(context.offset_minutes);
        writer.u64(context.seed);
    });
}

pub(crate) fn read(reader: &mut ByteReader<'_>) -> Result<RecalcContext, EngineError> {
    RecalcContext {
        utc_millis: reader.f64()?,
        offset_minutes: reader.i32()?,
        seed: reader.u64()?,
    }
    .validate()
}

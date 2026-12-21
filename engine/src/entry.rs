//! The wasm entry. The page loads the `.wasm` once per document and
//! talks to it in the engine's language (R110–R112): it writes a request's
//! bytes into memory the module gives it, calls `engine_answer`, and reads the
//! answer's bytes back. The engine holds no global state (R131): the page keeps
//! the handle `engine_new` gives it and passes it to every call.
//!
//! Exports: `alloc`, `dealloc`, `engine_new`, `engine_free`, `engine_answer`.
//! Imports: `env.now`, the page's clock in milliseconds, for the time budget
//! (R90); `env.format` and `env.format_read`, the page's formatter (R238).

use crate::shapes::shaped;
use crate::wire::engine::Engine;

#[cfg(target_arch = "wasm32")]
#[link(wasm_import_module = "env")]
unsafe extern "C" {
    /// The page's clock in milliseconds (`performance.now()`).
    fn now() -> f64;
    /// R238: the text of a value in a format code, by the formatter cells
    /// are drawn with. `code` and `text` are UTF-8 in this module's memory;
    /// `kind` is `FormatValue::kind`, plus 8 when the code is the format of
    /// the cell the value was read from; `number` its number, `clock` the
    /// recalculation's local milliseconds or NaN. Answers the text's length
    /// in UTF-8 bytes, which the page keeps until `format_read`, or -1 when
    /// the code is not a format code. It never calls back into the module.
    fn format(
        code: *const u8,
        code_len: usize,
        kind: u32,
        number: f64,
        text: *const u8,
        text_len: usize,
        clock: f64,
    ) -> i32;
    /// Writes the text the last `format` kept into `into`, which holds as
    /// many bytes as `format` answered.
    fn format_read(into: *mut u8);
}

/// The page's formatter (R238).
#[cfg(target_arch = "wasm32")]
fn formatter(ask: &crate::format_host::FormatAsk<'_>) -> Option<String> {
    let text = match ask.value {
        crate::format_host::FormatValue::Text(text) => text,
        _ => "",
    };
    // SAFETY: the pointers and lengths are of strings alive across the
    // call; the import only reads them.
    let length = unsafe {
        format(
            ask.code.as_ptr(),
            ask.code.len(),
            ask.value.kind() | if ask.cell { 8 } else { 0 },
            ask.value.number(),
            text.as_ptr(),
            text.len(),
            ask.now,
        )
    };
    let length = usize::try_from(length).ok()?;
    let mut bytes = vec![0u8; length];
    if length > 0 {
        // SAFETY: `bytes` holds exactly the length `format` answered.
        unsafe { format_read(bytes.as_mut_ptr()) };
    }
    String::from_utf8(bytes).ok()
}

/// The page's clock (R90).
#[cfg(target_arch = "wasm32")]
fn clock() -> f64 {
    // SAFETY: an import that takes nothing and answers a number.
    unsafe { now() }
}

/// Outside the browser, milliseconds since the Unix epoch.
#[cfg(not(target_arch = "wasm32"))]
fn clock() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |since| since.as_secs_f64() * 1000.0)
}

/// `len` bytes of memory for the page to write a request into, zeroed. The
/// page hands them back with `dealloc(ptr, len)`.
#[unsafe(no_mangle)]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    Box::into_raw(vec![0u8; len].into_boxed_slice()).cast::<u8>()
}

/// Frees memory `alloc` or `engine_answer` gave out.
///
/// # Safety
///
/// `ptr` and `len` are exactly what `alloc` was given and gave, or what
/// `engine_answer` gave and wrote as the answer's length, and are freed once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dealloc(ptr: *mut u8, len: usize) {
    if ptr.is_null() {
        return;
    }
    // SAFETY: the caller hands back a boxed slice this module made.
    drop(unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, len)) });
}

/// A new engine over an empty document, with every function shape (R59a). One
/// document per engine.
#[unsafe(no_mangle)]
pub extern "C" fn engine_new() -> *mut Engine {
    let engine = Engine::new(shaped(), clock);
    #[cfg(target_arch = "wasm32")]
    let engine = engine.formatting(formatter);
    Box::into_raw(Box::new(engine))
}

/// Frees an engine and its document.
///
/// # Safety
///
/// `engine` came from `engine_new` and is freed once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn engine_free(engine: *mut Engine) {
    if engine.is_null() {
        return;
    }
    // SAFETY: the caller hands back a box this module made.
    drop(unsafe { Box::from_raw(engine) });
}

/// Answers one request (R112). Reads `len` bytes at `request`, writes the
/// answer's length to `answer_len`, and gives the answer's bytes, which the
/// page frees with `dealloc(answer, answer_len)`. The request's memory stays
/// the page's.
///
/// A null `engine` or `answer_len` answers null, with length 0 written when
/// `answer_len` can take it.
///
/// # Safety
///
/// `engine` is null or came from `engine_new`; `request` holds `len`
/// readable bytes (or `len` is 0); `answer_len` is null or points at 4
/// writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn engine_answer(
    engine: *mut Engine,
    request: *const u8,
    len: usize,
    answer_len: *mut u32,
) -> *mut u8 {
    if answer_len.is_null() {
        return std::ptr::null_mut();
    }
    if engine.is_null() {
        // SAFETY: the caller hands over 4 writable bytes.
        unsafe { answer_len.write_unaligned(0) };
        return std::ptr::null_mut();
    }
    // SAFETY: the caller keeps the handle alive and doesn't share it.
    let engine = unsafe { &mut *engine };
    let request = if len == 0 {
        &[][..]
    } else {
        // SAFETY: the caller hands over `len` readable bytes.
        unsafe { std::slice::from_raw_parts(request, len) }
    };
    let answer = engine.answer(request).into_boxed_slice();
    // `Engine::answer` keeps an answer to 4 bytes of length (R110); one that
    // still didn't fit answers nothing rather than a clamped length.
    let Ok(length) = u32::try_from(answer.len()) else {
        // SAFETY: the caller hands over 4 writable bytes.
        unsafe { answer_len.write_unaligned(0) };
        return std::ptr::null_mut();
    };
    // SAFETY: the caller hands over 4 writable bytes.
    unsafe { answer_len.write_unaligned(length) };
    Box::into_raw(answer).cast::<u8>()
}

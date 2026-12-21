//! Wall-clock limits for the tests that guard against slow paths. A limit is
//! set for a release build; a debug build, and a busy CI machine, can be many
//! times slower, so there the limit is only a guard against a hang or a blowup.

use std::time::Instant;

/// How much slower than release a debug build may be before a check fails.
const DEBUG_FACTOR: u32 = 30;

/// Fails when more than `release_ms` passed since `started` in a release
/// build, or `DEBUG_FACTOR` times that in a debug build.
#[track_caller]
pub(crate) fn within(started: Instant, release_ms: u32, what: &str) {
    let limit = if cfg!(debug_assertions) {
        release_ms * DEBUG_FACTOR
    } else {
        release_ms
    };
    let elapsed = started.elapsed();
    assert!(
        elapsed.as_millis() < u128::from(limit),
        "{what} took {elapsed:?}, limit {limit} ms"
    );
}

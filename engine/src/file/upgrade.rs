//! R231: the upgrade chain. A file a public beta version wrote is brought
//! up to the version this engine writes before the reader sees it, one
//! small step per format change (R120). A step is a pass over the file's
//! chunks: it never sees the document, and the reader has no branches by
//! version.
//!
//! Changing the format: add one to `MINOR`, add the step from the version
//! before it to the end of `STEPS` (`same` when an older file needs no
//! change to be read as the new version), and keep the golden files of
//! every version (R200). The tests fail until the chain has that step.

use crate::error::EngineError;
use crate::file::container::{Chunk, Framed, MAJOR, MINOR};

/// The first public beta version's minor: a file of this version or
/// a later one is upgraded. An earlier 0.x file is pre-release and is read
/// only as far as it reads (R201).
pub(crate) const FIRST_PUBLIC_BETA: u16 = 6;
const _: () = assert!(FIRST_PUBLIC_BETA <= MINOR);

/// One step: the chunks of one version become the chunks of the next. A
/// step that can't read what it is given answers `damaged_file`.
pub(crate) type UpgradeStep = fn(&mut Vec<Chunk>) -> Result<(), EngineError>;

/// The chain: step `n` takes a file of minor `FIRST_PUBLIC_BETA + n` to
/// the minor after it. It holds one step for every format change since
/// the first public beta version, in order, and a step is never changed
/// or taken out once a version with it is public.
pub(crate) const STEPS: &[UpgradeStep] = &[
    // 0.6 to 0.7 (R235): a reference gains a range part, the rows of a
    // range of Table fields. No 0.6 file holds one.
    same,
    // 0.7 to 0.8 (R236): one more range part, the rows of a list of Table
    // fields. No 0.7 file holds one.
    same,
    // 0.8 to 0.9 (R239): a Table with calculated fields is a slot tag of its
    // own. No 0.8 file holds one.
    same,
];

/// A step for a format change that older files need nothing for: a part
/// that is only added, and absent in an older file.
pub(crate) fn same(_: &mut Vec<Chunk>) -> Result<(), EngineError> {
    Ok(())
}

/// The file as this version would have written it. A file of this version,
/// of a newer one (R197), of a pre-release one or of another major is
/// given back as it is.
pub(crate) fn upgrade(framed: Framed) -> Result<Framed, EngineError> {
    through(framed, STEPS, FIRST_PUBLIC_BETA, MINOR)
}

/// `upgrade` over a given chain, for the tests' drill: `steps` start at
/// minor `first` and end at minor `current`.
pub(crate) fn through(
    mut framed: Framed,
    steps: &[UpgradeStep],
    first: u16,
    current: u16,
) -> Result<Framed, EngineError> {
    if framed.major != MAJOR || framed.minor < first || framed.minor >= current {
        return Ok(framed);
    }
    for step in &steps[usize::from(framed.minor - first)..] {
        step(&mut framed.chunks)?;
    }
    framed.minor = current;
    Ok(framed)
}

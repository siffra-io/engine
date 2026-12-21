//! R231: a file
//! a public beta version wrote is upgraded before the reader sees it, one
//! step per format change. The chain has no step yet, so the drill runs
//! the machinery over a chain of its own.

use crate::error::EngineError;
use crate::file::container::{Chunk, Framed, MAJOR, MINOR, SAFE};
use crate::file::upgrade::{FIRST_PUBLIC_BETA, STEPS, UpgradeStep, same, through, upgrade};

/// The drill's chain: versions 0.6, 0.7 and 0.8, two steps. Each step
/// leaves a chunk behind, and the second needs the first one's.
const FIRST: u16 = 6;
const NOW: u16 = 8;

fn first_step(chunks: &mut Vec<Chunk>) -> Result<(), EngineError> {
    chunks.push(Chunk::new(*b"ZONE", SAFE, b"6 to 7"));
    Ok(())
}

fn second_step(chunks: &mut Vec<Chunk>) -> Result<(), EngineError> {
    if !chunks.iter().any(|chunk| &chunk.tag == b"ZONE") {
        return Err(EngineError::DamagedFile);
    }
    chunks.push(Chunk::new(*b"ZTWO", SAFE, b"7 to 8"));
    Ok(())
}

const DRILL: &[UpgradeStep] = &[first_step, second_step];

fn file(major: u16, minor: u16, chunks: &[&[u8; 4]]) -> Framed {
    Framed {
        major,
        minor,
        chunks: chunks.iter().map(|tag| Chunk::new(**tag, SAFE, b"x")).collect(),
    }
}

fn tags(framed: &Framed) -> Vec<String> {
    framed
        .chunks
        .iter()
        .map(|chunk| String::from_utf8_lossy(&chunk.tag).into_owned())
        .collect()
}

#[test]
fn r231_the_chain_has_one_step_for_every_format_change_since_the_first_public_beta() {
    assert_eq!(
        STEPS.len(),
        usize::from(MINOR - FIRST_PUBLIC_BETA),
        "a format change adds its step to file/upgrade.rs: {MINOR} is the minor, {FIRST_PUBLIC_BETA} the first public beta's"
    );
}

#[test]
fn r231_an_older_public_beta_file_runs_every_step_since_its_version_in_order() {
    let upgraded = through(file(MAJOR, 6, &[b"DOCU"]), DRILL, FIRST, NOW).unwrap();
    assert_eq!((upgraded.major, upgraded.minor), (MAJOR, NOW));
    assert_eq!(tags(&upgraded), ["DOCU", "ZONE", "ZTWO"]);
    // A file one version old runs only the last step, which finds what the
    // first step left in it when that version wrote it.
    let upgraded = through(file(MAJOR, 7, &[b"DOCU", b"ZONE"]), DRILL, FIRST, NOW).unwrap();
    assert_eq!(upgraded.minor, NOW);
    assert_eq!(tags(&upgraded), ["DOCU", "ZONE", "ZTWO"]);
}

#[test]
fn r231_a_file_of_this_version_a_newer_one_or_a_pre_release_one_is_left_as_it_is() {
    for (major, minor) in [
        (MAJOR, NOW),
        (MAJOR, NOW + 1),
        (MAJOR, FIRST - 1),
        (MAJOR, 0),
        (MAJOR + 1, 6),
    ] {
        let left = through(file(major, minor, &[b"DOCU"]), DRILL, FIRST, NOW).unwrap();
        assert_eq!((left.major, left.minor), (major, minor));
        assert_eq!(tags(&left), ["DOCU"]);
    }
}

#[test]
fn r231_a_step_that_cant_read_its_file_refuses_the_whole_file() {
    // A 0.7 file without what 0.7 always wrote.
    let refused = through(file(MAJOR, 7, &[b"DOCU"]), DRILL, FIRST, NOW);
    assert_eq!(refused.err(), Some(EngineError::DamagedFile));
}

#[test]
fn r231_a_step_that_changes_nothing_still_moves_the_version_on() {
    let upgraded = through(file(MAJOR, 6, &[b"DOCU"]), &[same], 6, 7).unwrap();
    assert_eq!((upgraded.minor, tags(&upgraded)), (7, vec!["DOCU".to_string()]));
}

#[test]
fn r231_todays_files_need_no_step() {
    let today = upgrade(file(MAJOR, MINOR, &[b"DOCU"])).unwrap();
    assert_eq!((today.minor, tags(&today)), (MINOR, vec!["DOCU".to_string()]));
}

//! Prints a `.grid` workbook file as text (R200): its header, each chunk
//! with its flags, and each known chunk's contents.
//!
//! `cargo run -q --manifest-path tools/grid-dump/Cargo.toml -- <file.grid>`
//!.

use std::process::ExitCode;

fn main() -> ExitCode {
    let Some(path) = std::env::args().nth(1) else {
        eprintln!("usage: grid-dump <file.grid>");
        return ExitCode::FAILURE;
    };
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) => {
            eprintln!("{path}: {error}");
            return ExitCode::FAILURE;
        }
    };
    match siffra_engine::dump(&bytes) {
        Ok(text) => {
            print!("{text}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{path}: {}", error.kind().model_name());
            ExitCode::FAILURE
        }
    }
}

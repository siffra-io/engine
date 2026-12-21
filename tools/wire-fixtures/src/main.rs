//! Byte fixtures for the app's TypeScript wire codec (R110–R113).
//!
//! The app writes its requests to `<dir>/requests/*.bin` (scripts/wire-fixtures.ts).
//! For each one, in name order, the engine reads it, writes the same request back
//! (`<dir>/engine/<name>.request.bin`), answers it on one engine
//! (`<name>.answer.bin`), and prints both (`<name>.txt`, R113). The app's test
//! then checks its bytes equal the engine's and that it reads every answer.

use std::fs;
use std::path::Path;

use siffra_engine::Keys;
use siffra_engine::entry::engine_new;
use siffra_engine::print;
use siffra_engine::wire::request::{read_request, write_request};

fn main() {
    let dir = std::env::args().nth(1).expect("usage: wire-fixtures <fixtures dir>");
    let dir = Path::new(&dir);
    let out = dir.join("engine");
    fs::create_dir_all(&out).expect("engine dir");
    let mut names: Vec<_> = fs::read_dir(dir.join("requests"))
        .expect("requests dir")
        .map(|entry| entry.expect("entry").path())
        .filter(|path| path.extension().is_some_and(|e| e == "bin"))
        .collect();
    names.sort();
    // SAFETY: one engine, made here and used only by this thread until the process ends.
    let engine = unsafe { &mut *engine_new() };
    // One key table across requests, as the engine keeps: an ask only finds keys an apply named.
    let mut keys = Keys::default();
    for path in names {
        let name = path.file_stem().expect("name").to_string_lossy().to_string();
        let bytes = fs::read(&path).expect("request");
        let (id, request) = read_request(&bytes, &mut keys).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let again = write_request(&request, id, &keys).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let answer = engine.answer(&bytes);
        fs::write(out.join(format!("{name}.request.bin")), &again).expect("write");
        fs::write(out.join(format!("{name}.answer.bin")), &answer).expect("write");
        fs::write(out.join(format!("{name}.txt")), format!("{}\n{}", print(&bytes), print(&answer))).expect("write");
    }
}

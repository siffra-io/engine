//! R200, R231: golden files, small `.grid` files in
//! `tests/files/<version>/`. Each opens with the current reader into the
//! document its `.txt` describes, recalculated. Every version from the
//! first public beta version on keeps its folder, and its `.grid` files
//! are never changed or deleted: an older one opens upgraded.
//!
//! `GRID_GOLDEN_WRITE=1 cargo test file_golden` writes the files of this
//! version that don't exist yet, and the descriptions that don't; it never
//! changes one that exists.

use std::fmt::Write;
use std::path::{Path, PathBuf};

use super::file_format::{newer_file, workbook};
use crate::address::Root;
use crate::file::{KeptFile, open, save};
use crate::*;

fn functions() -> Functions {
    super::recalc::functions()
}

fn files() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/files")
}

/// This version's folder, `0.1`.
fn version() -> String {
    format!("{}.{}", crate::file::MAJOR, crate::file::MINOR)
}

fn writing() -> bool {
    std::env::var_os("GRID_GOLDEN_WRITE").is_some()
}

/// A slot as a person reads it: a formula as its text, a value as it is,
/// with its look and rule.
fn slot(doc: &Document, s: &Slot, own: Option<Root>, functions: &Functions) -> String {
    let mut out = String::new();
    if let Some(style) = s.style {
        let _ = write!(out, "look {} ", style.0);
    }
    if let Some(rule) = s.validation {
        let _ = write!(out, "rule {} ", rule.0);
    }
    match &s.input {
        Input::Formula(formula) => {
            let value = Value::List(crate::shared::Shared::new(
                List::from_slots([Slot::from(formula.clone())]).unwrap(),
            ));
            match doc.printed(value, own, functions) {
                Ok(Value::List(list)) => {
                    let _ = write!(out, "{:?}", list.get(0).map(|s| &s.input));
                }
                other => {
                    let _ = write!(out, "{other:?}");
                }
            }
        }
        Input::Value(value) => match doc.printed(value.clone(), own, functions) {
            Ok(printed) => {
                let _ = write!(out, "{printed:?}");
            }
            Err(error) => {
                let _ = write!(out, "{error:?}");
            }
        },
        Input::Text(text) => {
            let _ = write!(out, "text {text:?}");
        }
    }
    out
}

/// The document as the golden files describe it: what it holds, by name,
/// and every result once recalculated.
pub(super) fn describe(doc: &mut Document, functions: &Functions) -> String {
    doc.recalc(functions);
    let mut out = String::new();
    for (id, block) in doc.blocks() {
        let own = Some(Root::Block(id));
        let _ = writeln!(out, "block {}", id.0);
        for (key, s) in block.object().entries() {
            match s.value() {
                Some(Value::Grid(grid)) => {
                    let _ = writeln!(
                        out,
                        "  {key}: grid lines {:?} {:?} {:?} {:?} {:?} {:?}",
                        grid.row_styles().collect::<Vec<_>>(),
                        grid.column_styles().collect::<Vec<_>>(),
                        grid.row_sizes().collect::<Vec<_>>(),
                        grid.column_sizes().collect::<Vec<_>>(),
                        grid.row_validations().collect::<Vec<_>>(),
                        grid.column_validations().collect::<Vec<_>>(),
                    );
                    let data = doc.keys().id(key).unwrap();
                    for ((row, column), cell) in grid.cells() {
                        let name = crate::address::column_letters(column);
                        let text = match &cell.input {
                            Input::Formula(formula) => {
                                let at = Address::block(id).then(Step::Key(data)).then(Step::Cell(row, column));
                                let mut text = String::new();
                                if let Some(style) = cell.style {
                                    let _ = write!(text, "look {} ", style.0);
                                }
                                if let Some(rule) = cell.validation {
                                    let _ = write!(text, "rule {} ", rule.0);
                                }
                                text + &doc
                                    .formula_text(formula, &at, functions)
                                    .unwrap_or_else(|e| format!("{e:?}"))
                            }
                            _ => slot(doc, cell, own, functions),
                        };
                        let _ = writeln!(out, "    {name}{} {text}", row + 1);
                    }
                }
                _ => {
                    let _ = writeln!(out, "  {key}: {}", slot(doc, s, own, functions));
                }
            }
        }
    }
    for (id, item) in &doc.names {
        let content = match &item.content {
            Named::Value(s) => slot(doc, s, None, functions),
            Named::Reference(reference) => format!("{reference:?}"),
        };
        let _ = writeln!(out, "name {} {:?}: {content}", id.0, item.name);
    }
    for sheet in doc.sheets() {
        let _ = write!(out, "sheet {} {:?}", sheet.id.0, sheet.name);
        if sheet.hidden {
            let _ = write!(out, " hidden");
        }
        if let Some(color) = &sheet.color {
            let _ = write!(out, " colour {color:?}");
        }
        if sheet.locked {
            let _ = write!(out, " locked");
        }
        let _ = writeln!(out);
    }
    for (id, comment) in doc.comments() {
        let _ = writeln!(out, "comment {} at {:?}: {:?}", id.0, comment.anchor, comment.object());
    }
    for (id, style) in doc.named_styles() {
        let _ = writeln!(
            out,
            "named style {} {:?}: look {}{}",
            id.0,
            style.name,
            style.look.0,
            if style.removed { ", removed" } else { "" }
        );
    }
    if !doc.settings().is_empty() {
        let _ = writeln!(out, "settings: {:?}", doc.settings());
    }
    for id in 1..=doc.styles.seats() as u32 {
        if let Some(look) = doc.styles().look(StyleId(id)) {
            let _ = writeln!(out, "look {id}: {look:?}");
        }
    }
    for id in 1..=doc.validations.seats() as u32 {
        if let Some(rule) = doc.validations().get(ValidationId(id)) {
            let _ = writeln!(out, "rule {id}: {rule:?}");
        }
    }
    // R239 (0.9): a Table without calculated fields reads as it did before
    // there were any.
    out = out.replace(" field_formulas: {},", "");
    let mut results: Vec<String> = doc
        .formula_slots()
        .into_iter()
        .map(|at| {
            let read = super::fingerprint::answer(doc.result(&at));
            format!("result {at:?}: {read}")
        })
        .collect();
    results.sort();
    for line in results {
        let _ = writeln!(out, "{line}");
    }
    // Keys by name, not by the document's own ids.
    let mut named = String::new();
    let mut rest = out.as_str();
    while let Some(at) = rest.find("KeyId(") {
        named.push_str(&rest[..at]);
        let digits = &rest[at + 6..];
        let end = digits.find(')').unwrap();
        let id: u32 = digits[..end].parse().unwrap();
        let _ = write!(named, "Key({:?})", doc.keys().key(KeyId(id)).unwrap_or("?"));
        rest = &digits[end + 1..];
    }
    named.push_str(rest);
    named
}

/// This version's golden files, made from documents the tests build.
fn this_version() -> Vec<(&'static str, Vec<u8>)> {
    let functions = functions();
    let mut book = workbook();
    let doc = book.engine.document_mut();
    doc.recalc(&functions);
    vec![
        (
            "empty",
            save(&Document::new(), &functions, false, &KeptFile::default()).bytes,
        ),
        ("workbook", save(doc, &functions, false, &KeptFile::default()).bytes),
        (
            "workbook-with-results",
            save(doc, &functions, true, &KeptFile::default()).bytes,
        ),
        ("newer-minor", newer_file()),
        // A list rule's source and a look's fill that read a Table: such a
        // file opened to `damaged_file` until its rules and looks were
        // compiled after the blocks.
        ("rules-read-blocks", {
            let mut page = super::file_format::rule_reads_block();
            let doc = page.engine.document_mut();
            doc.recalc(&functions);
            save(doc, &functions, false, &KeptFile::default()).bytes
        }),
        // R235 (0.7): a Name that holds a range of Table fields.
        ("field-range", {
            let mut page = super::field_ranges::named_range_page();
            let doc = page.engine.document_mut();
            doc.recalc(&functions);
            save(doc, &functions, false, &KeptFile::default()).bytes
        }),
        // R236 (0.8): a Name that holds a list of Table fields.
        ("field-list", {
            let mut page = super::field_lists::named_list_page();
            let doc = page.engine.document_mut();
            doc.recalc(&functions);
            save(doc, &functions, false, &KeptFile::default()).bytes
        }),
        // R239 (0.9): calculated fields, of a Table with rows and of one
        // without.
        ("calculated-fields", {
            let mut page = super::calculated_fields::golden_page();
            let doc = page.engine.document_mut();
            doc.recalc(&functions);
            save(doc, &functions, false, &KeptFile::default()).bytes
        }),
    ]
}

#[test]
fn r200_this_versions_golden_files_are_kept() {
    let dir = files().join(version());
    for (name, bytes) in this_version() {
        let path = dir.join(format!("{name}.grid"));
        if !path.exists() {
            assert!(writing(), "{} is missing: run with GRID_GOLDEN_WRITE=1", path.display());
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(&path, &bytes).unwrap();
        }
    }
}

#[test]
fn r200_every_golden_file_opens_to_its_description() {
    let functions = functions();
    let mut seen = 0;
    let mut versions: Vec<PathBuf> = std::fs::read_dir(files()).unwrap().map(|e| e.unwrap().path()).collect();
    versions.sort();
    // Every version since the first public beta keeps its folder, and no
    // other version has one (R231).
    let mut names: Vec<String> = versions
        .iter()
        .map(|v| v.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    names.sort_by_key(|name| name.split_once('.').and_then(|(_, minor)| minor.parse::<u16>().ok()));
    let kept: Vec<String> = (crate::file::upgrade::FIRST_PUBLIC_BETA..=crate::file::MINOR)
        .map(|minor| format!("{}.{minor}", crate::file::MAJOR))
        .collect();
    assert_eq!(
        names, kept,
        "tests/files keeps the golden files of every version since the first public beta version"
    );
    for version in versions {
        let mut paths: Vec<PathBuf> = std::fs::read_dir(&version)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        paths.sort();
        for path in paths.iter().filter(|p| p.extension().is_some_and(|e| e == "grid")) {
            let bytes = std::fs::read(path).unwrap();
            let (mut doc, _, info) = open(&bytes, &functions).unwrap_or_else(|e| panic!("{}: {e:?}", path.display()));
            let text = format!(
                "version {}.{}, unknown parts kept {}, at risk {}\n{}",
                info.major,
                info.minor,
                info.kept,
                info.at_risk,
                describe(&mut doc, &functions)
            );
            let dumped = crate::file::dump(&bytes).unwrap();
            assert!(
                dumped.starts_with("GRID ") && !dumped.contains("don't read"),
                "{dumped}"
            );
            let described = path.with_extension("txt");
            if !described.exists() && writing() {
                std::fs::write(&described, &text).unwrap();
            }
            let want =
                std::fs::read_to_string(&described).unwrap_or_else(|_| panic!("{} has no description", path.display()));
            assert_eq!(text, want, "{} opens to another document", path.display());
            seen += 1;
        }
    }
    assert!(seen >= 4, "the golden files are missing");
}

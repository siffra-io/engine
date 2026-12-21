//! R192–R200: the workbook file. Every document saves and opens back to
//! itself (its fingerprint, after a recalculation, with formulas by
//! their text), and an opened document saves to bytes that save to
//! themselves.

use super::fingerprint::fingerprint;
use super::recalc::Sheet;
use crate::file::{KeptFile, open, save};
use crate::*;

/// Saves `doc`, opens the bytes, and checks the opened document is the
/// same one and saves to the same bytes. Answers the bytes.
fn round_trip(doc: &mut Document, functions: &Functions) -> Vec<u8> {
    doc.settle_busy(true);
    doc.recalc(functions);
    let saved = save(doc, functions, false, &KeptFile::default());
    assert_eq!(saved.left_out, 0);
    let (mut back, _, info) = open(&saved.bytes, functions).unwrap_or_else(|e| panic!("open: {e:?}"));
    assert_eq!((info.major, info.minor, info.results), (0, 8, 0));
    let again = save(&back, functions, false, &KeptFile::default());
    back.recalc(functions);
    // Formulas compare by their text (R199: a reference that can't be
    // written is saved as `#REF!`, as R55 prints it); everything else, and
    // every result, exactly.
    assert_eq!(formula_texts(&mut back, functions), formula_texts(doc, functions));
    let want = without_trees(&named_keys(&fingerprint(doc), doc));
    let got = without_trees(&named_keys(&fingerprint(&mut back), &back));
    if want != got {
        for (a, b) in want.lines().zip(got.lines()) {
            if a != b {
                panic!("first difference:\n saved  {a}\n opened {b}");
            }
        }
        panic!("lengths differ:\n{want}\n---\n{got}");
    }
    // Written afresh, an opened document saves to bytes that open to the
    // same document and that then save to themselves. (Saved unedited, it
    // keeps the file's own bytes: R197.)
    let (mut third, _, _) = open(&again.bytes, functions).unwrap();
    assert!(
        save(&third, functions, false, &KeptFile::default()).bytes == again.bytes,
        "saving settles"
    );
    third.recalc(functions);
    assert_eq!(formula_texts(&mut third, functions), formula_texts(doc, functions));
    saved.bytes
}

/// A fingerprint with key ids written as their keys, and its lines sorted:
/// a key's id is the document's own, not something the file keeps (R192).
fn named_keys(text: &str, doc: &Document) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find("KeyId(") {
        out.push_str(&rest[..at]);
        let digits = &rest[at + 6..];
        let end = digits.find(')').unwrap();
        let id: u32 = digits[..end].parse().unwrap();
        let _ = std::fmt::Write::write_fmt(&mut out, format_args!("Key({:?})", doc.keys().key(KeyId(id))));
        rest = &digits[end + 1..];
    }
    out.push_str(rest);
    let mut lines: Vec<&str> = out.lines().collect();
    lines.sort_unstable();
    lines.join("\n")
}

/// Every formula's text, by address.
/// Each is read as if typed again, as opening reads it, so a range written
/// with its ends swapped (`$B$1:A7`) reads in order (`A$1:$B7`).
fn formula_texts(doc: &mut Document, functions: &Functions) -> String {
    let mut lines = Vec::new();
    for at in doc.formula_slots() {
        let formula = doc.formula_at(&at).unwrap();
        let text = doc
            .formula_text(&formula, &at, functions)
            .unwrap_or_else(|e| format!("{e:?}"));
        let text = match doc.compile(&text, &at, functions) {
            Ok(typed) => doc.formula_text(&typed, &at, functions).unwrap_or(text),
            Err(_) => text,
        };
        lines.push(format!("{at:?} {text}"));
    }
    named_keys(&lines.join("\n"), doc)
}

/// A fingerprint with each formula's tree left out.
fn without_trees(text: &str) -> String {
    const START: &str = "formula ";
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(START) {
        out.push_str(&rest[..at + START.len()]);
        let mut depth = 0i32;
        let mut end = rest.len();
        for (i, c) in rest[at + START.len()..].char_indices() {
            match c {
                '(' | '{' | '[' => depth += 1,
                ')' | '}' | ']' => {
                    depth -= 1;
                    if depth < 0 {
                        end = at + START.len() + i;
                        break;
                    }
                }
                _ => {}
            }
        }
        out.push('…');
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

#[test]
fn r192_a_sheet_of_values_and_formulas_opens_back_to_itself() {
    let mut s = Sheet::new();
    s.put("A1", "North");
    s.put("A2", "12.5");
    s.put("A3", "=A2*2");
    s.put("B1", "=SUM(A2:A3)");
    s.put("B2", "=A1&\"!\"");
    s.put("B3", "=Sheet!A2+1");
    for row in 5..40 {
        s.put(&format!("C{row}"), &format!("{row}"));
        s.put(&format!("D{row}"), &format!("=C{row}*2"));
    }
    let at = s.at("E1");
    s.doc.set_slot(&at, Slot::new(Value::boolean(true))).unwrap();
    let at = s.at("E2");
    s.doc
        .set_slot(&at, Slot::new(Value::Literal(Literal::Date(45000.0))))
        .unwrap();
    let at = s.at("E3");
    s.doc.set_slot(&at, Slot::new(Value::error(ErrorKind::Div0))).unwrap();
    let functions = s.functions.clone();
    round_trip(&mut s.doc, &functions);
}

use super::PushRow;
use super::wire::{Page, formula_text};
use crate::file::{Chunk, DERIVED, MUST, SAFE, frame, read_formulas, write_version};
use crate::value::Reason;

fn functions() -> Functions {
    super::recalc::functions()
}

fn named_block(page: &mut Page, name: &str, data: Value) -> BlockId {
    let doc = page.engine.document_mut();
    let block = doc.add_block();
    doc.set_block_name(block, name).unwrap();
    set(page, block, "data", Slot::new(data));
    block
}

/// Sets a property straight on the document, its formula texts compiled
/// for the block (some values here don't go over the wire).
fn set(page: &mut Page, block: BlockId, key: &str, mut slot: Slot) {
    let doc = page.engine.document_mut();
    let at = Address::block(block).then(Step::Key(doc.keys.intern(key)));
    doc.set_property(block, key, crate::formulas_as_text::texts_emptied(&slot))
        .unwrap();
    crate::file::compile_at(doc, &mut slot, &at, &functions()).unwrap_or_else(|e| panic!("{key}: {e:?}"));
    doc.set_property(block, key, slot)
        .unwrap_or_else(|e| panic!("{key}: {e:?}"));
}

/// Custom colours, a default font and size and a default Table look (R224).
fn workbook_settings() -> Object {
    let colors = List::from_slots(["#2B59F0", "#C4470B"].map(|c| Slot::new(Value::text(c)))).unwrap();
    let mut look = Object::new();
    look.set("preset", Slot::new(Value::text("Banded"))).unwrap();
    let mut settings = Object::new();
    settings.set("colors", Slot::new(colors.into())).unwrap();
    settings.set("font", Slot::new(Value::text("Geist"))).unwrap();
    settings.set("size", Slot::new(Value::number(13.0))).unwrap();
    settings.set("table_look", Slot::new(look.into())).unwrap();
    settings
}

/// A workbook with something of every kind the file holds.
pub(super) fn workbook() -> Page {
    let mut page = Page::new();
    let doc = page.engine.document_mut();
    add_looks_and_rules(doc, 3, 2);
    doc.add_sheet("Plan").unwrap();
    let notes = doc.add_sheet("Notes").unwrap();
    doc.set_sheet_hidden(notes, true).unwrap();
    doc.set_sheet_color(notes, Some("#C4470B")).unwrap();
    // R223: a locked sheet, and below a locked block.
    let rates = doc.add_sheet("Rates").unwrap();
    doc.set_sheet_locked(rates, true).unwrap();
    // R224: the workbook's settings.
    doc.put_settings(workbook_settings()).unwrap();
    // R225 to R227: a named style, a look based on it (look 4), and a
    // removed named style whose look stays.
    let input = doc.add_named_style("Input", StyleId(1)).unwrap();
    let mut font = Object::new();
    font.set("bold", Slot::new(Value::boolean(true))).unwrap();
    doc.add_style(LookParts {
        font: Some(font),
        based_on: Some(input),
        ..LookParts::default()
    })
    .unwrap();
    let old = doc.add_named_style("Old", StyleId(2)).unwrap();
    doc.remove_named_style(old).unwrap();
    let january = page.grid(
        "January",
        &[(0, 0, "4"), (1, 0, "=A1*2"), (0, 1, "North"), (2, 2, "=SUM(A1:A2)")],
    );
    let mut table = Table::new(&["Task", "Hours", "Twice"]).unwrap();
    for (task, hours) in [("Design", 3.0), ("Build", 5.0), ("Ship", 1.5)] {
        table
            .push_row(vec![
                Slot::new(Value::text(task)),
                Slot::new(Value::number(hours)),
                formula_text("=[@Hours]*2"),
            ])
            .unwrap();
    }
    // Sizes in 8 px steps (R219): a tall row and a wide field.
    table.set_row_height(1, Some(5)).unwrap();
    let hours = table.fields()[1].id;
    table.set_field_width(hours, Some(20)).unwrap();
    page.engine
        .document_mut()
        .with_grid(january, |grid| {
            grid.set_row_size(0, Some(6))?;
            grid.set_column_size(1, Some(255))
        })
        .unwrap();
    let tasks = named_block(&mut page, "Tasks", table.into());
    let list = List::from_slots([
        Slot::new(Value::text("Base")),
        formula_text("=January!A1+1"),
        Slot::new(Value::Literal(Literal::Duration(1.25))),
    ])
    .unwrap();
    set(&mut page, tasks, "options", Slot::new(list.into()));
    let mut array = Array::new(2, 3).unwrap();
    array
        .set(0, 0, Slot::new(Value::Literal(Literal::Date(45123.0))))
        .unwrap();
    array.set(1, 2, formula_text("=January!A2")).unwrap();
    set(&mut page, tasks, "grid", Slot::new(array.into()));
    let mut inner = Object::new();
    inner.set("deep", formula_text("=Tasks.total*3")).unwrap();
    inner.set("flag", Slot::new(Value::boolean(false))).unwrap();
    let mut styled = Slot::new(Value::Literal(Literal::Time(0.5)));
    styled.style = Some(StyleId(2));
    styled.validation = Some(ValidationId(1));
    inner.set("styled", styled).unwrap();
    set(&mut page, tasks, "nested", Slot::new(inner.into()));
    set(&mut page, tasks, "total", formula_text("=SUM(Tasks[Hours])"));
    let mut based = Slot::new(Value::number(7.0));
    based.style = Some(StyleId(4));
    set(&mut page, tasks, "based", based);
    let reason = Reason::new("custom_reason")
        .with(Value::number(3.0))
        .with(Value::text("x"));
    let error = Value::error_because(ErrorKind::Value, &Address::block(tasks), reason);
    set(&mut page, tasks, "broken", Slot::new(error));
    set(&mut page, tasks, "_locked", Slot::new(Value::boolean(true)));
    let doc = page.engine.document_mut();
    doc.add_named_item("Rate", Slot::new(Value::number(0.2))).unwrap();
    let doubled = doc.add_named_item("Doubled", Slot::empty()).unwrap();
    let mut slot = formula_text("=Rate*2");
    crate::file::compile_at(doc, &mut slot, &Address::name(doubled), &functions()).unwrap();
    doc.change_named_item(doubled, Named::Value(slot)).unwrap();
    let message = comment("Check this");
    let at = page.cell(january, 0, 0);
    page.engine.document_mut().add_comment(at, message).unwrap();
    // Every look and rule in use, so none is left out (R195).
    for (row, style, rule) in [(5, 1, 2), (6, 3, 1)] {
        let mut slot = Slot::new(Value::number(1.0));
        slot.style = Some(StyleId(style));
        slot.validation = Some(ValidationId(rule));
        let at = page.cell(january, row, 0);
        page.engine.document_mut().set_slot(&at, slot).unwrap();
    }
    page
}

#[test]
fn r194_a_workbook_with_every_kind_of_part_opens_back_to_itself() {
    let mut page = workbook();
    round_trip(page.engine.document_mut(), &functions());
}

/// Looks `1..=styles` and validation objects `1..=rules`, as
/// `document_with_ids` makes them.
fn add_looks_and_rules(doc: &mut Document, styles: u32, rules: u32) {
    for n in 0..styles {
        let mut fill = Object::new();
        fill.set("n", Slot::new(Value::number(f64::from(n)))).unwrap();
        let parts = LookParts {
            fill: Some(fill),
            ..LookParts::default()
        };
        doc.add_style(parts).unwrap();
    }
    for n in 0..rules {
        let mut rule = Object::new();
        rule.set("n", Slot::new(Value::number(f64::from(n)))).unwrap();
        doc.add_validation(rule).unwrap();
    }
}

fn save_plain(doc: &mut Document) -> Vec<u8> {
    doc.settle_busy(true);
    save(doc, &functions(), false, &KeptFile::default()).bytes
}

fn chunk<'a>(chunks: &'a [Chunk], tag: &[u8; 4]) -> &'a Chunk {
    chunks.iter().find(|chunk| &chunk.tag == tag).unwrap()
}

fn replace(chunks: &mut [Chunk], tag: &[u8; 4], raw: &[u8]) {
    let at = chunks.iter().position(|chunk| &chunk.tag == tag).unwrap();
    chunks[at] = Chunk::new(*tag, chunks[at].flags, raw);
}

fn opened(bytes: &[u8]) -> (Document, KeptFile, OpenInfo) {
    open(bytes, &functions()).unwrap_or_else(|e| panic!("open: {e:?}"))
}

fn comment(content: &str) -> Object {
    let mut message = Object::new();
    message.set("content", Slot::new(Value::text(content))).unwrap();
    message.set("person", Slot::new(Value::text("Siffra"))).unwrap();
    message
        .set("timestamp", Slot::new(Value::Literal(Literal::DateTime(1.0e12))))
        .unwrap();
    message
}

fn cell(doc: &mut Document, block: BlockId, row: u32, column: u32) -> Address {
    let data = doc.keys.intern("data");
    Address::block(block)
        .then(Step::Key(data))
        .then(Step::Cell(row, column))
}

fn shown(doc: &Document, at: &Address) -> String {
    format!("{:?}", doc.result(at).unwrap().value)
}

// --- R196: formulas written once -------------------------------------------------

#[test]
fn r196_a_column_of_one_formula_is_written_once() {
    let mut s = Sheet::new();
    for row in 1..=200 {
        s.put(&format!("A{row}"), &format!("{row}"));
        s.put(&format!("B{row}"), &format!("=A{row}*2"));
        s.put(&format!("C{row}"), &format!("=SUM($A$1:A{row})"));
    }
    s.put("D1", "=B1+C1");
    let functions = s.functions.clone();
    let bytes = round_trip(&mut s.doc, &functions);
    let framed = frame(&bytes).unwrap();
    let formulas = read_formulas(&chunk(&framed.chunks, b"FMLA").raw().unwrap()).unwrap();
    assert_eq!(formulas.len(), 3, "{formulas:?}");
    // 600 formula cells, each about one byte of index once compressed.
    assert!(bytes.len() < 2_000, "{} bytes", bytes.len());
}

// --- R195: ids, gaps and counters --------------------------------------------------

#[test]
fn r195_ids_keep_their_gaps_and_counters_go_on() {
    let mut s = Sheet::new();
    let doc = &mut s.doc;
    let second = doc.add_block();
    doc.set_block_name(second, "Second").unwrap();
    let third = doc.add_block();
    doc.set_block_name(third, "Third").unwrap();
    doc.remove_block(second).unwrap();
    let plan = doc.add_sheet("Plan").unwrap();
    doc.add_sheet("Notes").unwrap();
    doc.remove_sheet(plan).unwrap();
    let rate = doc.add_named_item("Rate", Slot::new(Value::number(1.0))).unwrap();
    doc.add_named_item("Other", Slot::new(Value::number(2.0))).unwrap();
    doc.remove_named_item(rate).unwrap();
    let message = comment("a");
    let at = Address::block(third).then(Step::Key(doc.keys.intern("_name")));
    let first = doc.add_comment(at.clone(), message.clone()).unwrap();
    doc.add_comment(at.clone(), message.clone()).unwrap();
    doc.remove_comment(first).unwrap();
    let functions = s.functions.clone();
    let bytes = round_trip(&mut s.doc, &functions);
    let (mut back, _, _) = opened(&bytes);
    let ids = |doc: &mut Document| {
        let block = doc.add_block();
        let sheet = doc.add_sheet("Later").unwrap();
        let name = doc.add_named_item("Later", Slot::new(Value::number(3.0))).unwrap();
        let at = Address::block(block).then(Step::Key(doc.keys.intern("_name")));
        doc.set_block_name(block, "Laterblock").unwrap();
        let comment = doc.add_comment(at, message.clone()).unwrap();
        (block, sheet, name, comment)
    };
    assert_eq!(format!("{:?}", ids(&mut back)), format!("{:?}", ids(&mut s.doc)));
}

#[test]
fn r195_looks_and_rules_nothing_uses_are_left_out_and_their_ids_stay_taken() {
    let mut s = Sheet::new();
    add_looks_and_rules(&mut s.doc, 3, 2);
    let at = s.at("A1");
    let mut slot = Slot::new(Value::number(1.0));
    slot.style = Some(StyleId(2));
    slot.validation = Some(ValidationId(2));
    s.doc.set_slot(&at, slot).unwrap();
    let bytes = save_plain(&mut s.doc);
    let (mut back, _, _) = opened(&bytes);
    let looks: Vec<bool> = (1..=3).map(|id| back.styles().look(StyleId(id)).is_some()).collect();
    assert_eq!(looks, [false, true, false]);
    let rules: Vec<bool> = (1..=2)
        .map(|id| back.validations().get(ValidationId(id)).is_some())
        .collect();
    assert_eq!(rules, [false, true]);
    let mut fill = Object::new();
    fill.set("n", Slot::new(Value::number(9.0))).unwrap();
    let look = LookParts {
        fill: Some(fill),
        ..LookParts::default()
    };
    assert_eq!(back.add_style(look).unwrap(), StyleId(4));
    assert_eq!(back.add_validation(Object::new()).unwrap(), ValidationId(3));
}

#[test]
fn r195_the_outline_lists_every_look_and_rule_past_the_gaps_a_save_left() {
    // The bug: the outline counted looks instead of ids, so after a reopen
    // with ids 2 and 4 it listed up to id 2 and never the look added next.
    let mut s = Sheet::new();
    add_looks_and_rules(&mut s.doc, 4, 4);
    let at = s.at("A1");
    let mut slot = Slot::new(Value::number(1.0));
    slot.style = Some(StyleId(2));
    slot.validation = Some(ValidationId(2));
    s.doc.set_slot(&at, slot).unwrap();
    let at = s.at("A2");
    let mut slot = Slot::new(Value::number(2.0));
    slot.style = Some(StyleId(4));
    slot.validation = Some(ValidationId(4));
    s.doc.set_slot(&at, slot).unwrap();
    let bytes = save_plain(&mut s.doc);
    let (mut back, _, _) = opened(&bytes);
    let listed = |doc: &Document| {
        let outline = doc.outline(&functions()).unwrap();
        let looks: Vec<u32> = outline.styles.iter().map(|style| style.id.0).collect();
        let rules: Vec<u32> = outline.validations.iter().map(|(id, _)| id.0).collect();
        (looks, rules)
    };
    assert_eq!(listed(&back), (vec![2, 4], vec![2, 4]));
    let mut fill = Object::new();
    fill.set("n", Slot::new(Value::number(9.0))).unwrap();
    let look = LookParts {
        fill: Some(fill),
        ..LookParts::default()
    };
    assert_eq!(back.add_style(look).unwrap(), StyleId(5));
    assert_eq!(back.add_validation(Object::new()).unwrap(), ValidationId(5));
    assert_eq!(listed(&back), (vec![2, 4, 5], vec![2, 4, 5]));
    // A second save and reopen keeps the ids in use, and the outline has them all.
    let at = cell(&mut back, BlockId(0), 0, 0);
    let mut slot = Slot::new(Value::number(3.0));
    slot.style = Some(StyleId(5));
    slot.validation = Some(ValidationId(5));
    back.set_slot(&at, slot).unwrap();
    let bytes = save_plain(&mut back);
    let (again, _, _) = opened(&bytes);
    assert_eq!(listed(&again), (vec![4, 5], vec![4, 5]));
}

// --- R198: saved results -----------------------------------------------------------

#[test]
fn r198_saved_results_paint_first_and_read_stale_until_the_app_recalculates() {
    let mut page = workbook();
    let functions = functions();
    let doc = page.engine.document_mut();
    doc.recalc(&functions);
    let with = save(doc, &functions, true, &KeptFile::default());
    let without = save(doc, &functions, false, &KeptFile::default());
    assert!(with.bytes.len() > without.bytes.len());
    assert_eq!(&frame(&with.bytes).unwrap().chunks.last().unwrap().tag, b"RSLT");
    let (mut back, _, info) = opened(&with.bytes);
    assert_eq!(info.results, 1);
    let doc = page.engine.document_mut();
    let formula = cell(doc, BlockId(0), 1, 0);
    let there = cell(&mut back, BlockId(0), 1, 0);
    assert_eq!(shown(&back, &there), shown(doc, &formula));
    assert!(back.result(&there).unwrap().stale, "first paint only (R198)");
    back.recalc(&functions);
    assert_eq!(
        named_keys(&fingerprint(&mut back), &back),
        named_keys(&fingerprint(doc), doc)
    );
    // Results whose stamp isn't this file's are dropped.
    let other = {
        let mut s = Sheet::new();
        s.put("A1", "=1+1");
        save_plain(&mut s.doc)
    };
    let mut chunks = frame(&other).unwrap().chunks;
    chunks.push(frame(&with.bytes).unwrap().chunks.pop().unwrap());
    let (_, _, info) = opened(&write_version(&chunks, 0, 1));
    assert_eq!(info.results, 2);
}

#[test]
fn r198_a_document_not_yet_calculated_saves_no_results_for_its_formulas() {
    let mut s = Sheet::new();
    s.put("A1", "2");
    s.put("A2", "=A1*3");
    let bytes = save(&s.doc, &s.functions, true, &KeptFile::default()).bytes;
    let (mut back, _, info) = opened(&bytes);
    assert_eq!(info.results, 1);
    let at = cell(&mut back, BlockId(0), 1, 0);
    let read = back.result(&at).unwrap();
    assert!(read.stale);
    assert_eq!(format!("{:?}", read.value), format!("{:?}", Value::Empty));
}

// --- R193, R199: what open refuses -------------------------------------------------

#[test]
fn r199_open_refuses_what_isnt_a_grid_file_or_is_damaged_or_newer() {
    let mut page = workbook();
    let bytes = save_plain(page.engine.document_mut());
    let functions = functions();
    let refused = |bytes: &[u8]| open(bytes, &functions).err();
    assert_eq!(refused(b""), Some(EngineError::NotAGridFile));
    assert_eq!(refused(b"PK\x03\x04 not ours"), Some(EngineError::NotAGridFile));
    assert_eq!(refused(&bytes[..bytes.len() - 1]), Some(EngineError::DamagedFile));
    assert_eq!(refused(&bytes[..9]), Some(EngineError::DamagedFile));
    let mut flipped = bytes.clone();
    let middle = flipped.len() / 2;
    flipped[middle] ^= 0x20;
    assert_eq!(refused(&flipped), Some(EngineError::DamagedFile));
    let chunks = frame(&bytes).unwrap().chunks;
    assert_eq!(refused(&write_version(&chunks, 1, 0)), Some(EngineError::NewerFile));
    let newer = crate::file::MINOR + 1;
    let (_, _, info) = opened(&write_version(&chunks, 0, newer));
    assert_eq!((info.major, info.minor), (0, newer), "a newer minor opens");
    // A chunk of 1.0 missing, or out of order.
    let without: Vec<Chunk> = chunks.iter().filter(|c| &c.tag != b"DOCU").cloned().collect();
    assert_eq!(refused(&write_version(&without, 0, 1)), Some(EngineError::DamagedFile));
    let mut swapped = chunks.clone();
    swapped.swap(1, 2);
    assert_eq!(refused(&write_version(&swapped, 0, 1)), Some(EngineError::DamagedFile));
}

#[test]
fn r199_a_file_whose_document_an_edit_would_refuse_is_damaged() {
    let mut s = Sheet::new();
    let doc = &mut s.doc;
    let other = doc.add_block();
    doc.set_block_name(other, "Shhet").unwrap();
    let bytes = save_plain(doc);
    let mut chunks = frame(&bytes).unwrap().chunks;
    let texts = chunk(&chunks, b"TEXT").raw().unwrap();
    let at = texts.windows(5).position(|w| w == b"Shhet").unwrap();
    let mut texts = texts.clone();
    texts[at..at + 5].copy_from_slice(b"Sheet");
    replace(&mut chunks, b"TEXT", &texts);
    assert_eq!(
        open(&write_version(&chunks, 0, 1), &functions()).err(),
        Some(EngineError::DamagedFile)
    );
}

#[test]
fn r193_no_damaged_byte_or_cut_panics_open() {
    let mut page = workbook();
    let bytes = save_plain(page.engine.document_mut());
    let functions = functions();
    for at in 0..bytes.len() {
        for flip in [0x01, 0x80, 0xff] {
            let mut damaged = bytes.clone();
            damaged[at] ^= flip;
            let _ = open(&damaged, &functions);
        }
        let _ = open(&bytes[..at], &functions);
    }
    // Chunks that frame well but say nonsense inside: each raw byte changed.
    let chunks = frame(&bytes).unwrap().chunks;
    for (index, chunk) in chunks.iter().enumerate() {
        let raw = chunk.raw().unwrap();
        for at in 0..raw.len() {
            let mut raw = raw.clone();
            raw[at] = raw[at].wrapping_add(1 + (at % 7) as u8);
            let mut chunks = chunks.clone();
            chunks[index] = Chunk::new(chunk.tag, chunk.flags, &raw);
            let _ = open(&write_version(&chunks, 0, 1), &functions);
        }
    }
}

// --- R197, R200: the v1/v2 drill -----------------------------------------------------

/// A file a newer 0.x wrote: this version's chunks, plus parts this engine doesn't
/// know, and a property of a kind it doesn't know.
pub(super) fn newer_file() -> Vec<u8> {
    let mut s = Sheet::new();
    s.put("A1", "4");
    s.put("A2", "=A1*2");
    let sheet = s.sheet;
    s.doc
        .set_property(sheet, "rate", Slot::new(Value::number(12345.678)))
        .unwrap();
    let bytes = save_plain(&mut s.doc);
    let mut chunks = frame(&bytes).unwrap().chunks;
    // The number's tag and 8 bytes become a sized kind of 8 bytes.
    let blocks = chunk(&chunks, b"BLCK").raw().unwrap();
    let number = [&[1u8][..], &12345.678f64.to_le_bytes()].concat();
    let at = blocks.windows(9).position(|w| w == number).unwrap();
    let sized = [&[70u8, 8][..], &12345.678f64.to_le_bytes()].concat();
    let blocks = [&blocks[..at], &sized[..], &blocks[at + 9..]].concat();
    replace(&mut chunks, b"BLCK", &blocks);
    chunks.push(Chunk::new(*b"ZSAF", SAFE, b"kept after an edit"));
    chunks.push(Chunk::new(*b"ZRSK", 0, b"lost after an edit"));
    chunks.push(Chunk::new(*b"ZDRV", DERIVED, b"dropped after an edit"));
    write_version(&chunks, 0, crate::file::MINOR + 1)
}

#[test]
fn r200_the_drill_a_reader_opens_a_file_of_a_newer_minor() {
    let bytes = newer_file();
    let (mut doc, file, info) = opened(&bytes);
    assert_eq!(
        (info.major, info.minor, info.kept, info.at_risk),
        (0, crate::file::MINOR + 1, 3, 2)
    );
    let rate = Address::block(BlockId(0)).then(Step::Key(doc.keys.intern("rate")));
    let Value::Error(error) = doc.result(&rate).unwrap().value else {
        panic!("a newer kind")
    };
    assert_eq!(error.kind, ErrorKind::Value);
    assert_eq!(&*error.reason.as_ref().unwrap().code, "newer_kind");
    // Saved with no edit: the very same bytes.
    let again = save(&doc, &functions(), false, &file);
    assert_eq!(again.bytes, bytes);
    assert_eq!(again.left_out, 0);
    // Saved after an edit: written afresh, safe-to-copy parts kept.
    let mut edited = file.clone();
    edited.edited = true;
    let fresh = save(&doc, &functions(), false, &edited);
    assert_eq!(fresh.left_out, 2);
    let framed = frame(&fresh.bytes).unwrap();
    assert_eq!((framed.major, framed.minor), (0, 8));
    let tags: Vec<&[u8; 4]> = framed.chunks.iter().map(|c| &c.tag).collect();
    assert!(
        tags.contains(&b"ZSAF") && !tags.contains(&b"ZRSK") && !tags.contains(&b"ZDRV"),
        "{tags:?}"
    );
}

#[test]
fn r197_a_part_that_must_be_understood_refuses_the_file() {
    let mut s = Sheet::new();
    let bytes = save_plain(&mut s.doc);
    let mut chunks = frame(&bytes).unwrap().chunks;
    chunks.push(Chunk::new(*b"ZMST", MUST, b"needed"));
    assert_eq!(
        open(&write_version(&chunks, 0, 5), &functions()).err(),
        Some(EngineError::NewerFile)
    );
}

#[test]
fn r197_an_edit_over_the_wire_makes_the_next_save_fresh() {
    let mut page = Page::new();
    let Reply::Open(Ok(info)) = page.send(Request::Open(newer_file())) else {
        panic!("open")
    };
    assert_eq!(info.at_risk, 2);
    let Reply::Save(Ok(kept)) = page.send(Request::Save(false)) else {
        panic!("save")
    };
    assert_eq!(kept.bytes, newer_file());
    let at = cell(page.engine.document_mut(), BlockId(0), 2, 0);
    page.apply(vec![Operation::SetValue {
        at,
        value: Value::number(1.0),
    }]);
    let Reply::Save(Ok(fresh)) = page.send(Request::Save(false)) else {
        panic!("save")
    };
    assert_eq!(fresh.left_out, 2);
}

// --- Random documents, lines shifted lazily ---------------------------------------------

#[test]
fn r196_random_documents_with_shifted_lines_open_back_to_themselves() {
    use super::graph_fuzz::{Random, formula};
    let seeds: u64 = std::env::var("GRID_FILE_SEEDS")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(12);
    for seed in 1..=seeds {
        let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut page = Page::new();
        add_looks_and_rules(page.engine.document_mut(), 3, 2);
        let blocks = [page.grid("Sheet", &[]), page.grid("Other", &[(0, 0, "1")])];
        // Every look and rule kept in use, so none is left out (R195).
        let keep = page.grid("Keep", &[]);
        for n in 0..3 {
            let mut slot = Slot::new(Value::number(1.0));
            slot.style = Some(StyleId(n + 1));
            slot.validation = Some(ValidationId(n % 2 + 1));
            let at = page.cell(keep, n, 0);
            page.engine.document_mut().set_slot(&at, slot).unwrap();
        }
        for step in 0..80 {
            let block = blocks[usize::from(random.below(100) >= 80)];
            let (row, column) = (random.below(12), random.below(4));
            let at = page.cell(block, row as u32, column as u32);
            let grid = at.clone();
            let grid = Address {
                root: grid.root,
                path: grid.path[..1].to_vec(),
            };
            let axis = if random.below(2) == 0 {
                Axis::Rows
            } else {
                Axis::Columns
            };
            let rect = |random: &mut Random| {
                let (rows, columns) = (random.below(3) as u32, random.below(2) as u32);
                (
                    (row as u32, row as u32 + rows),
                    (column as u32, column as u32 + columns),
                )
            };
            let operation = match random.below(17) {
                10 => {
                    let (rows, columns) = rect(&mut random);
                    Operation::CopyCells {
                        from: block,
                        rows,
                        columns,
                        to: blocks[random.below(2) as usize],
                        at: (random.below(12) as u32, random.below(4) as u32),
                    }
                }
                11 => {
                    let (rows, columns) = rect(&mut random);
                    Operation::MoveCells {
                        from: block,
                        rows,
                        columns,
                        to: blocks[random.below(2) as usize],
                        at: (random.below(12) as u32, random.below(4) as u32),
                    }
                }
                12 => Operation::SetStyle {
                    at,
                    style: Some(StyleId(random.below(3) as u32 + 1)),
                },
                13 => Operation::SetValidation {
                    at,
                    validation: Some(ValidationId(random.below(2) as u32 + 1)),
                },
                14 => Operation::SetLineStyle {
                    at: grid,
                    axis,
                    line: row as u32,
                    style: Some(StyleId(random.below(3) as u32 + 1)),
                },
                15 => Operation::SetLineSize {
                    at: grid,
                    axis,
                    line: row as u32,
                    size: Some(random.below(20) as u32 + 4),
                },
                16 => Operation::SetLineValidation {
                    at: grid,
                    axis,
                    line: column as u32,
                    validation: Some(ValidationId(random.below(2) as u32 + 1)),
                },
                0..=2 => Operation::SetValue {
                    at,
                    value: Value::number(random.below(9) as f64),
                },
                3..=6 => Operation::SetFormula {
                    at,
                    text: formula(random.below(12), random.below(5) as i64 - 2, row, column, "Other"),
                },
                7 => Operation::InsertLines {
                    block,
                    axis: if random.below(2) == 0 {
                        Axis::Rows
                    } else {
                        Axis::Columns
                    },
                    at: row as u32,
                    count: random.below(3) as u32 + 1,
                },
                8 => Operation::DeleteLines {
                    block,
                    axis: if random.below(3) == 0 {
                        Axis::Columns
                    } else {
                        Axis::Rows
                    },
                    at: row as u32,
                    count: random.below(2) as u32 + 1,
                },
                9 => Operation::SetValue {
                    at,
                    value: Value::text("t"),
                },
                _ => Operation::SetValue {
                    at,
                    value: Value::Literal(Literal::Date(45000.0 + random.below(9) as f64)),
                },
            };
            let _ = page.send(Request::Apply(Transaction::new(vec![operation])));
            if step % 20 == 19 {
                round_trip(page.engine.document_mut(), &super::recalc::functions());
            }
        }
    }
}

// --- A rule or look whose formula reads a block ----------------------------------

/// A workbook whose list rule takes its options from a Table's field, as
/// the app's Allowed values, List, Source `=Plan[Category]` stores it, with
/// rules like it on a Grid cell and a Grid column, and a look whose fill
/// reads the same Table.
pub(super) fn rule_reads_block() -> Page {
    let mut page = Page::new();
    let budget = page.grid("Budget", &[(0, 0, "Rent"), (1, 0, "Food"), (0, 1, "=A1")]);
    let mut table = Table::new(&["Category", "Limit"]).unwrap();
    for (category, limit) in [("Rent", 900.0), ("Food", 300.0)] {
        table
            .push_row(vec![Slot::new(Value::text(category)), Slot::new(Value::number(limit))])
            .unwrap();
    }
    let plan = named_block(&mut page, "Plan", table.into());
    let doc = page.engine.document_mut();
    doc.add_named_item("Cap", Slot::new(Value::number(1000.0))).unwrap();
    let mut rules = Vec::new();
    for fields in [
        vec![("allow", "list"), ("source", "=Plan[Category]")],
        vec![
            ("allow", "decimal"),
            ("op", "at_most"),
            ("value", "=SUM(Plan[Limit])+Cap"),
        ],
        vec![("allow", "list"), ("source", "=Budget!A1:A2")],
    ] {
        let mut object = Object::new();
        for (key, input) in fields {
            let slot = if input.starts_with('=') {
                formula_text(input)
            } else {
                Slot::new(Value::text(input))
            };
            object.set(key, slot).unwrap();
        }
        doc.compile_object_texts(&mut object, None, true, &functions()).unwrap();
        rules.push(doc.add_validation(object).unwrap());
    }
    let mut picked = Slot::new(Value::text("Food"));
    picked.validation = Some(rules[0]);
    let at = page.cell(budget, 3, 0);
    let doc = page.engine.document_mut();
    doc.set_slot(&at, picked).unwrap();
    doc.with_grid(budget, |grid| {
        grid.set_line_validation(crate::lines::Axis::Columns, 2, Some(rules[1]))
    })
    .unwrap();
    let mut capped = Slot::new(Value::number(2000.0));
    capped.validation = Some(rules[2]);
    let at = page.cell(budget, 4, 2);
    page.engine.document_mut().set_slot(&at, capped).unwrap();
    // A look whose fill reads the Table too.
    let doc = page.engine.document_mut();
    let mut fill = Object::new();
    fill.set("color", formula_text("=IF(SUM(Plan[Limit])>Cap,\"red\",\"green\")"))
        .unwrap();
    doc.compile_object_texts(&mut fill, None, true, &functions()).unwrap();
    let look = doc
        .add_style(LookParts {
            fill: Some(fill),
            ..LookParts::default()
        })
        .unwrap();
    let mut total = Slot::new(Value::number(1.0));
    total.style = Some(look);
    let at = page.cell(budget, 5, 0);
    page.engine.document_mut().set_slot(&at, total).unwrap();
    let _ = plan;
    page
}

#[test]
fn r199_a_rule_or_look_whose_formula_reads_a_block_opens_back() {
    let mut page = rule_reads_block();
    let bytes = round_trip(page.engine.document_mut(), &functions());
    let (mut back, _, _) = opened(&bytes);
    back.recalc(&functions());
    // The rules still judge: "Food" is one of Plan's categories.
    let picked = cell(&mut back, BlockId(0), 3, 0);
    assert_eq!(
        back.check(&picked).unwrap().and_then(|checked| checked.passes),
        Some(true)
    );
    // The look's fill is a formula again, not its text.
    let look = *back.styles().look(StyleId(1)).unwrap();
    let fill = back.styles().part(PartKind::Fill, look.fill.unwrap()).unwrap();
    assert!(matches!(fill.get("color").unwrap().input, Input::Formula(_)));
}

// --- Formulas that name cells far outside what a Grid holds ----------------------

/// QA E1: a formula that names a far cell (`=TAX2023` is
/// column TAX, row 2023) reads Empty and never changes the Grid, and the
/// document saves and opens back the same, whatever line counts the app
/// keeps in `_layout`. Only a window over the whole of it is refused
/// (R112): the page reads the lines it shows.
#[test]
fn r199_a_grid_whose_formulas_name_far_cells_opens_back() {
    let mut page = Page::new();
    let sheet = page.grid(
        "Calc",
        &[
            (0, 0, "7"),
            (1, 0, "=A5000"),
            (2, 0, "=Z1"),
            (3, 0, "=TAX2023"),
            (4, 0, "=A1+XFD1048576"),
            (5, 0, "=B4000+A1"),
        ],
    );
    // The line counts an older app kept after such a formula.
    let mut layout = Object::new();
    layout.set("columnCount", Slot::new(Value::number(13570.0))).unwrap();
    layout.set("rowCount", Slot::new(Value::number(2023.0))).unwrap();
    set(&mut page, sheet, "_layout", Slot::new(layout.into()));
    let bytes = round_trip(page.engine.document_mut(), &functions());
    let (mut back, _, _) = opened(&bytes);
    back.recalc(&functions());
    // The far cells read Empty, and nothing was put in the Grid for them.
    for (row, shown_as) in [(1, "Empty"), (2, "Empty"), (3, "Empty")] {
        let at = cell(&mut back, sheet, row, 0);
        assert_eq!(shown(&back, &at), shown_as, "row {row}");
    }
    for row in [4, 5] {
        let at = cell(&mut back, sheet, row, 0);
        assert_eq!(shown(&back, &at), "Literal(Number(7.0))", "row {row}");
    }
    let Some(Value::Grid(grid)) = back
        .block(sheet)
        .and_then(|block| block.get(crate::document::DATA))
        .and_then(Slot::value)
    else {
        panic!("the Grid");
    };
    assert_eq!(grid.cells().count(), 6);
    // What the page shows reads as ever; the whole of those lines at once
    // is more than a window holds.
    let window = |rows, columns| {
        back.window(&crate::WindowAsk {
            block: sheet,
            rows,
            columns,
            lanes: crate::wire::codes::lane::ALL,
        })
    };
    assert_eq!(window((0, 39), (0, 25)).map(|w| w.positions.len()), Ok(6));
    assert_eq!(window((0, 2022), (0, 13569)).map(|_| ()), Err(EngineError::OutOfRange));
}

// --- A formula next to a validation check (template issues 54 and 58) -------------

/// A form the way the app writes one: a block whose property `sales` has a
/// validation rule, and a Grid whose formulas read it. B2 and B3 read
/// references as they run (ROWS, ROW), C2 doesn't, and A2 has a rule of its
/// own that B4 reads.
fn form_and_readers() -> (Page, BlockId, BlockId, ValidationId) {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let plan = named_block(&mut page, "Plan", Value::number(0.0));
    let doc = page.engine.document_mut();
    let mut rule = Object::new();
    rule.set("allow", Slot::new(Value::text("decimal"))).unwrap();
    rule.set("op", Slot::new(Value::text("at_least"))).unwrap();
    rule.set("value", Slot::new(Value::number(0.0))).unwrap();
    let rule = doc.add_validation(rule).unwrap();
    let mut sales = Slot::new(Value::number(12000.0));
    sales.validation = Some(rule);
    set(&mut page, plan, "sales", sales);
    let forecast = page.grid(
        "Forecast",
        &[
            (0, 0, "Month"),
            (1, 0, "3"),
            (2, 0, "4"),
            (1, 1, "=ROWS(A$2:A2)*Plan.sales"),
            (2, 1, "=ROW()*Plan.sales"),
            (3, 1, "=ROWS(A$2:A3)*A2"),
            (1, 2, "=Plan.sales*2"),
            (2, 2, "=SUM(B2:B3)"),
        ],
    );
    let at = page.cell(forecast, 1, 0);
    let mut ruled = Slot::new(Value::number(3.0));
    ruled.validation = Some(rule);
    page.engine.document_mut().set_slot(&at, ruled).unwrap();
    (page, plan, forecast, rule)
}

const READERS: [(u32, u32); 5] = [(1, 1), (2, 1), (3, 1), (1, 2), (2, 2)];

fn readers(doc: &mut Document, forecast: BlockId) -> Vec<String> {
    READERS
        .iter()
        .map(|&(row, column)| {
            let at = cell(doc, forecast, row, column);
            format!("{:?}", doc.result(&at).map(|result| result.value))
        })
        .collect()
}

fn numbers(values: [f64; 5]) -> Vec<String> {
    values
        .iter()
        .map(|&n| format!("{:?}", Ok::<Value, EngineError>(Value::number(n))))
        .collect()
}

/// Template issues 54 and 58: a formula that reads references
/// as it runs first makes sure nothing it reads still waits. A validation
/// check waiting on the slot it reads counted, and checks run after every
/// formula, so on a whole recalculation the formula was left unanswered,
/// and so was all that read it. A check changes no value: only a formula
/// is waited for.
#[test]
fn r66_a_formula_never_waits_for_the_validation_check_of_what_it_reads() {
    let functions = crate::shapes::shaped();
    let (mut page, plan, forecast, rule) = form_and_readers();
    let doc = page.engine.document_mut();
    doc.recalc(&functions);
    let first = numbers([12000.0, 36000.0, 6.0, 24000.0, 48000.0]);
    assert_eq!(readers(doc, forecast), first);
    // The form field changes: its check and its readers wait together.
    let mut sales = Slot::new(Value::number(1000.0));
    sales.validation = Some(rule);
    doc.set_property(plan, "sales", sales).unwrap();
    doc.recalc(&functions);
    assert_eq!(readers(doc, forecast), numbers([1000.0, 3000.0, 6.0, 2000.0, 4000.0]));
}

#[test]
fn r199_formulas_that_read_a_ruled_form_field_answer_after_the_file_opens() {
    let functions = crate::shapes::shaped();
    let (mut page, _, forecast, _) = form_and_readers();
    let doc = page.engine.document_mut();
    doc.recalc(&functions);
    let first = readers(doc, forecast);
    assert_eq!(first, numbers([12000.0, 36000.0, 6.0, 24000.0, 48000.0]));
    for with_results in [false, true] {
        let bytes = save(doc, &functions, with_results, &KeptFile::default()).bytes;
        let (mut back, _, _) = open(&bytes, &functions).unwrap();
        back.recalc(&functions);
        assert_eq!(readers(&mut back, forecast), first, "results saved: {with_results}");
    }
}

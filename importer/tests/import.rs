//! The importer end to end, on a small hand-made workbook
//! (`fixtures/make_small.py`).

use grid_importer::engine::Session;

fn clock() -> f64 {
    0.0
}

fn small() -> grid_importer::Imported {
    let bytes = std::fs::read("tests/fixtures/small.xlsx").expect("the fixture");
    grid_importer::import(&bytes, "small.xlsx", clock, None).expect("imports")
}

#[test]
fn every_formula_it_takes_gives_excels_answer() {
    let report = small().report;
    assert_eq!(report.sheets, 2);
    assert_eq!(report.formulas, 6);
    // The link to another workbook keeps its last value.
    assert_eq!(report.left_out.count("reference to another workbook"), 1);
    assert_eq!(report.converted, 5);
    assert_eq!(report.compared, 5);
    // D2 and D4 are moved from the shared formula's anchor, D3.
    assert_eq!(report.same, 5, "{}", report.text());
    assert_eq!(report.refused.total(), 0);
}

#[test]
fn the_report_lists_what_didnt_come_across() {
    let report = small().report;
    assert_eq!(report.names, 1);
    assert_eq!(report.not_imported.total(), 0);
    let text = report.text();
    assert!(text.contains("Sales!C8 =[1]Other!A1"), "{text}");
}

#[test]
fn the_grid_file_opens_and_saves_the_same() {
    let grid = small().grid;
    let mut session = Session::new();
    session.open(&grid).expect("opens");
    let again = session.save(true).expect("saves");
    // Everything but the saved results, which the next recalculation
    // writes again (R198), is the same.
    let kept = |file: &[u8]| -> Vec<String> {
        siffra_engine::dump(file)
            .expect("dumps")
            .lines()
            .filter(|line| !line.contains("RSLT") && !line.starts_with("GRID "))
            .map(str::to_string)
            .collect()
    };
    assert_eq!(kept(&grid), kept(&again));
}

#[test]
fn dates_switches_counts_and_names_come_across() {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/types.xlsx"
    ))
    .expect("fixture");
    let report = grid_importer::import(&bytes, "types.xlsx", clock, None)
        .expect("imports")
        .report;
    let text = report.text();
    assert_eq!(report.converted, 6, "{text}");
    assert_eq!(report.same, 6, "{text}");
    assert_eq!(report.names, 1, "{text}");
    assert_eq!(
        report.rewritten.count("0 or 1 switch made FALSE or TRUE"),
        1,
        "{text}"
    );
    assert_eq!(
        report
            .rewritten
            .count("comparison counted as a number given to N"),
        2,
        "{text}"
    );
}

#[test]
fn the_cut_names_splits_and_glues() {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/cut.xlsx"
    ))
    .expect("fixture");
    let report = grid_importer::import(&bytes, "cut.xlsx", clock, None)
        .expect("imports")
        .report;
    let text = report.text();
    assert_eq!(report.same, 5, "{text}");
    // Inputs, Sales 2001, and the stacked table: the count over both reads
    // them in two parts rather than joining them.
    assert_eq!(report.blocks, 3, "{text}");
    assert_eq!(
        report
            .rewritten
            .count("cut: label and value pairs glued into an Inputs block"),
        3,
        "{text}"
    );
    assert_eq!(
        report
            .rewritten
            .count("cut: island split into stacked tables"),
        1,
        "{text}"
    );
    assert_eq!(
        report
            .rewritten
            .count("cut: title or label made a block's name"),
        2,
        "{text}"
    );
}

#[test]
fn frozen_panes_come_across() {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/frozen.xlsx"
    ))
    .expect("fixture");
    let imported = grid_importer::import(&bytes, "frozen.xlsx", clock, None).expect("imports");
    let report = imported.report;
    let text = report.text();
    let dump = siffra_engine::dump(&imported.grid).expect("dumps");
    // Each block's name, and what its `_look` holds.
    let mut found: Vec<(String, Vec<(&str, u32)>)> = Vec::new();
    for line in dump.lines() {
        if let Some((_, rest)) = line.split_once("_name: ") {
            let name = rest.split('"').nth(1).expect("a name").to_string();
            found.push((name, Vec::new()));
        } else if let Some((_, rest)) = line.split_once("_look: ") {
            for key in ["frozen_rows", "frozen_columns"] {
                if let Some((_, after)) = rest.split_once(&format!("\"{key}\"")) {
                    let (_, number) = after.split_once("Number(").expect("a number");
                    let number: f64 = number.split(')').next().unwrap().parse().unwrap();
                    found
                        .last_mut()
                        .expect("a block")
                        .1
                        .push((key, number as u32));
                }
            }
        }
    }
    let want = [
        ("Plan", vec![("frozen_rows", 1), ("frozen_columns", 2)]),
        // Rows 1 to 4 of the sheet, and the Grid starts at row 3.
        ("Scrolled", vec![("frozen_rows", 2)]),
        ("Beside 1", vec![]),
        ("Beside 2", vec![("frozen_columns", 1)]),
        ("Below 1", vec![]),
        ("Below 2", vec![]),
        ("Split", vec![]),
    ];
    let want: Vec<_> = want
        .into_iter()
        .map(|(name, look)| (name.to_string(), look))
        .collect();
    assert_eq!(found, want, "{text}");
    // Each block says it is a Grid, or the app draws it as a plugin's.
    let types = dump
        .lines()
        .filter(|l| l.contains("_type: ") && l.contains("\"grid-studio.grid\""))
        .count();
    assert_eq!(types, 7, "{dump}");
    assert_eq!(report.looks.frozen, (2, 2), "{text}");
    assert_eq!(report.looks.left.total(), 1, "{text}");
    assert_eq!(
        report
            .looks
            .left
            .count("frozen rows (no block goes on below them)"),
        1,
        "{text}"
    );
    assert_eq!(report.refused.total(), 0, "{text}");
}

#[test]
fn exact_rewrites_give_excels_answers() {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/differences.xlsx"
    ))
    .expect("fixture");
    let report = grid_importer::import(&bytes, "differences.xlsx", clock, None)
        .expect("imports")
        .report;
    let text = report.text();
    assert_eq!(report.same, 11, "{text}");
    // D5 holds two dates written as text, so that rewrite counts twice.
    for (label, times) in [
        ("range added up without its text cells", 1),
        ("IF with no else in a SUM: FALSE made 0", 1),
        ("ROW() or COLUMN() counted from the sheet", 1),
        ("date written as text in maths made a DATE (R136)", 2),
        ("empty key read as 0, as Excel does (R170)", 1),
        ("array formula over several cells: one INDEX per cell", 3),
        ("number written as text in criteria made a number", 1),
        ("DATE with a two-digit year: 1900 added, as Excel does", 1),
    ] {
        assert_eq!(report.rewritten.count(label), times, "{label}\n{text}");
    }
}

#[test]
fn looks_sizes_validation_and_comments_come_across() {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/looks.xlsx"
    ))
    .expect("fixture");
    let imported = grid_importer::import(&bytes, "looks.xlsx", clock, None).expect("imports");
    let report = imported.report;
    let text = report.text();
    let l = &report.looks;
    // Bold headings, the fill and border, the number format, wrapped
    // centred text: exact. The larger font: Large, close. The diagonal
    // border: left out.
    assert_eq!(
        (l.styled, l.exact, l.close, l.partly),
        (9, 7, 1, 1),
        "{text}"
    );
    assert_eq!(l.near.count("font size (Small or Large)"), 1, "{text}");
    assert_eq!(l.left.count("diagonal border"), 1, "{text}");
    assert_eq!(l.sized, (1, 1), "{text}");
    // The list and the whole-number rule come across; the custom rule
    // with a relative reference is left out.
    assert_eq!(l.validated, (9, 6), "{text}");
    assert_eq!(
        l.left.count("validation formula with relative references"),
        3,
        "{text}"
    );
    assert_eq!(l.comments, (1, 1), "{text}");
    assert_eq!(report.refused.total(), 0, "{text}");
    let dump = siffra_engine::dump(&imported.grid).expect("dumps");
    for word in [
        "\"bold\"",
        "\"#FFFF00\"",
        "\"0.00\"",
        "\"Low\"",
        "\"Check the price\"",
    ] {
        assert!(dump.contains(word), "{word} in\n{dump}");
    }
}

#[test]
fn a_function_grid_leaves_out_shows_name_and_keeps_its_formula() {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/left_out.xlsx"
    ))
    .expect("fixture");
    let imported = grid_importer::import(&bytes, "left_out.xlsx", clock, None).expect("imports");
    let report = imported.report;
    let text = report.text();
    // R245: every formula comes across, and none looks like an answer.
    assert_eq!((report.converted, report.same), (7, 0), "{text}");
    assert_eq!(
        report.differs.count("function Grid doesn't have"),
        7,
        "{text}"
    );
    assert_eq!(report.refused.total(), 0, "{text}");
    let dump = siffra_engine::dump(&imported.grid).expect("dumps");
    for name in [
        "AVERAGEA", "MAXA", "MINA", "STDEVA", "STDEVPA", "VARA", "VARPA",
    ] {
        assert!(
            dump.contains(&format!("{name}($A$1:$A$3)")),
            "{name} in\n{dump}"
        );
    }
}

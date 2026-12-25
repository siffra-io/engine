//! R245: the seven statistics functions that turn text and TRUE or FALSE
//! into numbers aren't in Grid. They show `#NAME?`, and a file that calls
//! them opens with their formulas as they were typed.

use super::recalc::Sheet;
use crate::file::{KeptFile, open, save};
use crate::functions::Definition;
use crate::shapes::{shaped, stub};
use crate::*;

const LEFT_OUT: [&str; 7] = ["AVERAGEA", "MAXA", "MINA", "STDEVA", "STDEVPA", "VARA", "VARPA"];

fn sheet(functions: Functions) -> Sheet {
    let mut s = Sheet::new();
    s.functions = functions;
    s
}

/// The function table as it was while the seven still had a shape.
fn with_their_shapes() -> Functions {
    let mut functions = shaped();
    for name in LEFT_OUT {
        let definition = Definition {
            min: 1,
            max: None,
            body: Some(stub),
            ..Definition::default()
        };
        functions.define(name, definition).unwrap();
    }
    functions
}

#[track_caller]
fn says_unknown_name(s: &mut Sheet, at: &str, name: &str) {
    let error = s.error(at);
    assert_eq!(error.kind, ErrorKind::Name, "{at}");
    let reason = format!("{:?}", error.reason);
    assert!(
        reason.contains("unknown_name") && reason.contains(name),
        "{at}: {reason}"
    );
}

fn formula_text(s: &mut Sheet, at: &str) -> String {
    let at = s.at(at);
    let formula = s.doc.formula_at(&at).unwrap();
    s.doc.formula_text(&formula, &at, &s.functions).unwrap()
}

#[test]
fn r245_the_seven_left_out_functions_show_name() {
    let mut s = sheet(shaped());
    s.put("A1", "4");
    for (row, name) in (1..).zip(LEFT_OUT) {
        assert!(s.functions.id(name).is_none(), "{name}");
        s.put(&format!("B{row}"), &format!("={name}(A1,5)"));
        s.put(&format!("C{row}"), &format!("=B{row}+1"));
    }
    // Any number of arguments, as with every name Grid doesn't know.
    s.put("D1", "=MAXA()");
    s.recalc();
    for (row, name) in (1..).zip(LEFT_OUT) {
        says_unknown_name(&mut s, &format!("B{row}"), name);
        says_unknown_name(&mut s, &format!("C{row}"), name);
        assert_eq!(formula_text(&mut s, &format!("B{row}")), format!("={name}(A1, 5)"));
    }
    says_unknown_name(&mut s, "D1", "MAXA");
}

#[test]
fn r245_a_file_that_calls_them_opens_with_its_formulas() {
    let mut old = sheet(with_their_shapes());
    old.put("A1", "4");
    for (row, name) in (1..).zip(LEFT_OUT) {
        old.put(&format!("B{row}"), &format!("={name}(A1,5)"));
    }
    old.put("C1", "=SUM(A1,MAXA(A1:A2))");
    old.recalc();
    assert_eq!(old.number("B1"), 4.0, "it returned its first argument");
    let bytes = save(&old.doc, &old.functions, false, &KeptFile::default()).bytes;

    let functions = shaped();
    let (doc, ..) = open(&bytes, &functions).expect("the file opens");
    let sheet = old.sheet;
    let mut new = Sheet { doc, functions, sheet };
    new.recalc();
    for (row, name) in (1..).zip(LEFT_OUT) {
        says_unknown_name(&mut new, &format!("B{row}"), name);
        assert_eq!(formula_text(&mut new, &format!("B{row}")), format!("={name}(A1, 5)"));
    }
    says_unknown_name(&mut new, "C1", "MAXA");
    assert_eq!(formula_text(&mut new, "C1"), "=SUM(A1, MAXA(A1:A2))");
    let again = save(&new.doc, &new.functions, false, &KeptFile::default()).bytes;
    assert!(again == bytes, "saved again, the same file");
}

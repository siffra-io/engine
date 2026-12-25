//! R59a: function shapes. Every name the app knows has a shape, and the stub
//! body returns its first argument as it is.

use super::recalc::Sheet;
use crate::functions::Definition;
use crate::kinds::ErrorKind;
use crate::shapes::{SHAPES, SPILL, shaped, stub};
use crate::*;

/// `Sheet` with the shaped function table instead of the made-up one.
fn sheet() -> Sheet {
    let mut s = Sheet::new();
    s.functions = shaped();
    s
}

/// A function that isn't written yet: a shape with the stub body.
fn with_a_stub() -> Sheet {
    let mut s = sheet();
    let definition = Definition {
        min: 1,
        max: None,
        body: Some(stub),
        ..Definition::default()
    };
    s.functions.define("TESTSTUB", definition).unwrap();
    s
}

fn compiles(s: &mut Sheet, text: &str) -> Result<Formula, EngineError> {
    let at = s.at("Z1");
    s.doc.compile(text, &at, &s.functions)
}

#[test]
fn r59a_every_app_function_has_a_shape() {
    let functions = shaped();
    // 484 copied from the app's list, without the seven R245 leaves out,
    // and SPILL.
    assert_eq!(SHAPES.len(), 477);
    for &(name, min, max, _) in SHAPES {
        let id = functions.id(name).unwrap_or_else(|| panic!("{name} didn't register"));
        let entry = functions.entry(id).unwrap();
        assert_eq!((entry.min, entry.max), (min, max), "{name}");
        assert!(entry.definition.body.is_some(), "{name} has the stub");
        assert!(!entry.definition.spills, "{name}");
        assert_eq!(
            entry.definition.volatile,
            matches!(name, "NOW" | "TODAY" | "RAND" | "RANDBETWEEN" | "RANDARRAY"),
            "{name}"
        );
    }
    let spill = functions.entry(functions.id(SPILL).unwrap()).unwrap();
    assert_eq!((spill.min, spill.max), (1, Some(1)));
    assert!(spill.definition.spills);
}

#[test]
fn r59a_shapes_copy_the_apps_argument_counts() {
    let functions = shaped();
    let counts = |name: &str| {
        let entry = functions.entry(functions.id(name).unwrap()).unwrap();
        (entry.min, entry.max)
    };
    assert_eq!(counts("SUM"), (1, None));
    assert_eq!(counts("SUMIFS"), (3, None));
    assert_eq!(counts("IF"), (1, Some(3)));
    assert_eq!(counts("ROUND"), (2, Some(2)));
    assert_eq!(counts("PI"), (0, Some(0)));
    assert_eq!(counts("MODE.SNGL"), (1, None));
    // Names compare without case (R87).
    assert_eq!(functions.id("sum"), functions.id("SUM"));
}

#[test]
fn r59a_conditional_extrema_have_the_same_pair_shape_as_sumifs() {
    let functions = shaped();
    for name in ["MAXIFS", "MINIFS"] {
        let id = functions.id(name).unwrap_or_else(|| panic!("{name} is not registered"));
        let entry = functions.entry(id).unwrap();
        assert_eq!((entry.min, entry.max), (3, None));
    }
}

#[test]
fn r59a_shapes_mark_lazy_and_reference_arguments() {
    let functions = shaped();
    let entry = |name: &str| functions.entry(functions.id(name).unwrap()).unwrap().clone();
    let r#if = entry("IF");
    assert_eq!(r#if.param(0).timing, Timing::Eager);
    assert_eq!(r#if.param(1).timing, Timing::Lazy);
    assert_eq!(r#if.param(2).timing, Timing::Lazy);
    assert_eq!(entry("ISREF").param(0).takes, Takes::Inspect);
    assert_eq!(entry("ISFORMULA").param(0).takes, Takes::Inspect);
    assert_eq!(entry("SUM").param(0).takes, Takes::Reference);
}

#[test]
fn r59a_the_stub_returns_its_first_argument_as_it_is() {
    let mut s = with_a_stub();
    s.put("A1", "4");
    s.put("B1", "=TESTSTUB(5,6)");
    s.put("B2", "=TESTSTUB(2.567,1)");
    s.put("B4", "=TESTSTUB(1,0)");
    s.put("B5", "=teststub(A1,0)+1");
    s.put("B6", "=TESTSTUB(\"text\",0)");
    s.recalc();
    assert_eq!(s.number("B1"), 5.0);
    assert_eq!(s.number("B2"), 2.567);
    assert_eq!(s.number("B4"), 1.0);
    assert_eq!(s.number("B5"), 5.0);
    assert!(matches!(s.value("B6"), Value::Literal(Literal::Text(t)) if &*t == "text"));
}

#[test]
fn r59a_a_range_argument_gives_its_value() {
    let mut s = with_a_stub();
    s.put("A1", "1");
    s.put("A2", "2");
    s.put("A3", "3");
    s.put("B1", "=TESTSTUB(A1:A3,0)");
    s.put("B2", "=TESTSTUB(A1:A2)");
    s.recalc();
    for at in ["B1", "B2"] {
        assert!(
            matches!(s.value(at), Value::Array(_) | Value::List(_)),
            "{at}: {:?}",
            s.value(at)
        );
    }
}

#[test]
fn r59a_an_omitted_first_argument_of_a_stub_returns_empty() {
    let mut s = with_a_stub();
    s.put("B1", "=TESTSTUB(,2)");
    s.recalc();
    assert!(s.value("B1").is_empty());
}

#[test]
fn r59a_an_error_in_the_first_argument_passes_through() {
    let mut s = sheet();
    s.put("B1", "=ABS(1/0)");
    s.recalc();
    assert_eq!(s.error("B1").kind, ErrorKind::Div0);
}

#[test]
fn r59a_too_few_or_too_many_arguments_give_the_shape_error() {
    let mut s = sheet();
    for text in ["=ROUND(1)", "=ABS(1,2)", "=PI(1)", "=SUMIFS(1,2)", "=SPILL()"] {
        assert_eq!(
            compiles(&mut s, text).err(),
            Some(EngineError::InvalidFormula),
            "{text}"
        );
    }
    for text in ["=ROUND(1,2)", "=SUM(1,2,3,4,5,6,7,8)", "=IF(1)", "=SUMIFS(1,2,3,4,5)"] {
        assert!(compiles(&mut s, text).is_ok(), "{text}");
    }
}

#[test]
fn r59a_an_unknown_name_stays_name() {
    let mut s = sheet();
    s.put("B1", "=NOTAFUNCTION(1)");
    s.put("B2", "=UNREGISTEREDFUNCTION()");
    s.recalc();
    assert_eq!(s.error("B1").kind, ErrorKind::Name);
    assert_eq!(s.error("B2").kind, ErrorKind::Name);
}

#[test]
fn r59a_spill_spills_its_value_unchanged() {
    let mut s = sheet();
    s.put("B2", "=SPILL({1,2;3,4})");
    s.put("D1", "=SPILL(SEQUENCE(3))");
    s.recalc();
    assert_eq!(s.number("C2"), 2.0);
    assert_eq!(s.number("B3"), 3.0);
    assert_eq!(s.number("C3"), 4.0);
    assert!(matches!(s.value("D1"),Value::Array(array) if (array.rows(),array.columns())==(3,1)));
    assert_eq!(s.number("D2"), 2.0);
    assert_eq!(s.number("D3"), 3.0);
    assert!(s.value("D4").is_empty());
}

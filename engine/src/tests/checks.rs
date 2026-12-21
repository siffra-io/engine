//! R66, R65: validation checks. Each slot with a validation id passes or
//! fails, kept in memory, recalculated when the value or a limit changes. The
//! engine never refuses an edit because of it.

use super::recalc::Sheet;
use crate::*;

fn word(text: &str) -> Slot {
    Slot::new(Value::text(text))
}

fn number(n: f64) -> Slot {
    Slot::new(Value::number(n))
}

/// A validation object from fields, some of them formulas typed for `at`.
fn rule(s: &mut Sheet, fields: &[(&str, &str)]) -> ValidationId {
    let mut object = Object::new();
    let at = s.at("A1");
    for (key, input) in fields {
        let slot = match *input {
            "TRUE" => Slot::new(Value::boolean(true)),
            "FALSE" => Slot::new(Value::boolean(false)),
            input if input.starts_with('=') => s.slot(input, &at),
            input => match input.parse::<f64>() {
                Ok(n) => number(n),
                Err(_) => word(input),
            },
        };
        object.set(key, slot).unwrap();
    }
    s.doc.add_validation(object).unwrap()
}

/// Puts a value under a validation and answers whether it passes.
fn passes(s: &mut Sheet, rule: ValidationId, value: Value) -> Result<bool, EngineError> {
    let at = s.at("B2");
    s.doc.set_slot(&at, Slot::new(value).with_validation(rule)).unwrap();
    s.recalc();
    s.doc.check(&at).map(|checked| checked.unwrap().passes.unwrap())
}

#[test]
fn r66_whole_and_decimal_numbers_with_an_op() {
    let mut s = Sheet::new();
    let whole = rule(
        &mut s,
        &[("allow", "whole"), ("op", "between"), ("min", "1"), ("max", "10")],
    );
    assert_eq!(passes(&mut s, whole, Value::number(5.0)), Ok(true));
    assert_eq!(passes(&mut s, whole, Value::number(10.0)), Ok(true));
    assert_eq!(passes(&mut s, whole, Value::number(11.0)), Ok(false));
    assert_eq!(passes(&mut s, whole, Value::number(2.5)), Ok(false));
    assert_eq!(passes(&mut s, whole, Value::text("5")), Ok(false));
    let decimal = rule(&mut s, &[("allow", "decimal"), ("op", "greater"), ("value", "0.5")]);
    assert_eq!(passes(&mut s, decimal, Value::number(0.75)), Ok(true));
    assert_eq!(passes(&mut s, decimal, Value::number(0.5)), Ok(false));
    for (op, expected) in [
        ("not_between", false),
        ("equal", false),
        ("not_equal", true),
        ("less", false),
        ("at_least", true),
        ("at_most", false),
    ] {
        let id = rule(
            &mut s,
            &[
                ("allow", "decimal"),
                ("op", op),
                ("min", "1"),
                ("max", "9"),
                ("value", "3"),
            ],
        );
        assert_eq!(passes(&mut s, id, Value::number(5.0)), Ok(expected), "{op}");
    }
}

#[test]
fn r66_required_empty_fails_and_otherwise_passes() {
    let mut s = Sheet::new();
    let required = rule(
        &mut s,
        &[
            ("allow", "whole"),
            ("op", "greater"),
            ("value", "0"),
            ("required", "TRUE"),
        ],
    );
    let optional = rule(&mut s, &[("allow", "whole"), ("op", "greater"), ("value", "0")]);
    assert_eq!(passes(&mut s, required, Value::Empty), Ok(false));
    assert_eq!(passes(&mut s, optional, Value::Empty), Ok(true));
}

#[test]
fn r66_limits_can_be_formulas_and_the_answer_recalculates() {
    let mut s = Sheet::new();
    s.put("H1", "10");
    let id = rule(&mut s, &[("allow", "whole"), ("op", "at_most"), ("value", "=$H$1")]);
    assert_eq!(passes(&mut s, id, Value::number(8.0)), Ok(true));
    let b2 = s.at("B2");
    s.put("H1", "5");
    let report = s.recalc();
    assert_eq!(report.checks, std::slice::from_ref(&b2));
    assert_eq!(s.doc.check(&b2).unwrap().unwrap().passes, Some(false));
    // The value changing rechecks too.
    s.doc
        .set_slot(&b2, Slot::new(Value::number(4.0)).with_validation(id))
        .unwrap();
    assert!(s.doc.check(&b2).unwrap().unwrap().stale);
    assert_eq!(s.recalc().checks, std::slice::from_ref(&b2));
    assert_eq!(s.doc.check(&b2).unwrap().unwrap().passes, Some(true));
}

#[test]
fn r66_a_formula_slot_is_checked_by_its_result() {
    let mut s = Sheet::new();
    let id = rule(&mut s, &[("allow", "whole"), ("op", "less"), ("value", "5")]);
    s.put("A1", "2");
    let b2 = s.at("B2");
    let formula = s.doc.compile("=A1*2", &b2, &s.functions).unwrap();
    s.doc.set_slot(&b2, Slot::from(formula).with_validation(id)).unwrap();
    s.recalc();
    assert_eq!(s.doc.check(&b2).unwrap().unwrap().passes, Some(true));
    s.put("A1", "3");
    s.recalc();
    assert_eq!(s.doc.check(&b2).unwrap().unwrap().passes, Some(false));
}

#[test]
fn r66_the_engine_never_refuses_an_edit_because_of_validation() {
    let mut s = Sheet::new();
    let id = rule(
        &mut s,
        &[("allow", "whole"), ("op", "less"), ("value", "5"), ("style", "stop")],
    );
    assert_eq!(passes(&mut s, id, Value::number(500.0)), Ok(false));
    assert_eq!(s.number("B2"), 500.0);
}

#[test]
fn r66_lists_of_options() {
    let mut s = Sheet::new();
    let options = List::from_slots([word("Red"), word("Blue")]).unwrap();
    let mut object = Object::new();
    object.set("allow", word("list")).unwrap();
    object.set("options", Slot::new(options.into())).unwrap();
    let id = s.doc.add_validation(object).unwrap();
    assert_eq!(passes(&mut s, id, Value::text("red")), Ok(true));
    assert_eq!(passes(&mut s, id, Value::text("Green")), Ok(false));
    // Options from a reference.
    s.put("H1", "Green");
    s.put("H2", "Gold");
    let id = rule(&mut s, &[("allow", "list"), ("options", "=$H$1:$H$3")]);
    assert_eq!(passes(&mut s, id, Value::text("gold")), Ok(true));
    s.put("H2", "Grey");
    s.recalc();
    let b2 = s.at("B2");
    assert_eq!(s.doc.check(&b2).unwrap().unwrap().passes, Some(false));
}

#[test]
fn r66_multiple_picks_are_counted_by_op() {
    let mut s = Sheet::new();
    let options = List::from_slots([word("a"), word("b"), word("c")]).unwrap();
    let mut object = Object::new();
    object.set("allow", word("list")).unwrap();
    object.set("options", Slot::new(options.into())).unwrap();
    object.set("multiple", Slot::new(Value::boolean(true))).unwrap();
    object.set("op", word("at_most")).unwrap();
    object.set("value", number(2.0)).unwrap();
    let id = s.doc.add_validation(object).unwrap();
    let picks = |items: &[&str]| Value::from(List::from_slots(items.iter().map(|item| word(item))).unwrap());
    assert_eq!(passes(&mut s, id, picks(&["a", "c"])), Ok(true));
    assert_eq!(passes(&mut s, id, picks(&["a", "b", "c"])), Ok(false));
    assert_eq!(passes(&mut s, id, picks(&["a", "z"])), Ok(false));
    assert_eq!(passes(&mut s, id, Value::text("b")), Ok(true));
}

#[test]
fn r66_dates_times_text_length_and_custom() {
    let mut s = Sheet::new();
    // 2026-11-07 is a Saturday: 20,764 days after 1970-01-01.
    let saturday = Value::Literal(Literal::Date(20_764.0));
    let any_day = rule(&mut s, &[("allow", "date"), ("op", "greater"), ("value", "0")]);
    assert_eq!(passes(&mut s, any_day, saturday), Ok(true));
    assert_eq!(passes(&mut s, any_day, Value::number(5.0)), Ok(false));
    let mut object = Object::new();
    object.set("allow", word("time")).unwrap();
    object.set("op", word("less")).unwrap();
    object
        .set("value", Slot::new(Value::Literal(Literal::Time(43_200_000.0))))
        .unwrap();
    let morning = s.doc.add_validation(object).unwrap();
    assert_eq!(
        passes(&mut s, morning, Value::Literal(Literal::Time(3_600_000.0))),
        Ok(true)
    );
    let short = rule(&mut s, &[("allow", "text_length"), ("op", "at_most"), ("value", "3")]);
    assert_eq!(passes(&mut s, short, Value::text("abc")), Ok(true));
    assert_eq!(passes(&mut s, short, Value::text("abcd")), Ok(false));
    s.put("H1", "3");
    let custom = rule(&mut s, &[("allow", "custom"), ("custom", "=$H$1>2")]);
    assert_eq!(passes(&mut s, custom, Value::number(1.0)), Ok(true));
    s.put("H1", "1");
    s.recalc();
    let b2 = s.at("B2");
    assert_eq!(s.doc.check(&b2).unwrap().unwrap().passes, Some(false));
    let any = rule(
        &mut s,
        &[("allow", "any"), ("dropdown", "TRUE"), ("input_message", "Hi")],
    );
    assert_eq!(passes(&mut s, any, Value::text("anything")), Ok(true));
}

#[test]
fn r66_a_slot_without_validation_has_no_answer() {
    let mut s = Sheet::new();
    s.put("B2", "1");
    s.recalc();
    let b2 = s.at("B2");
    assert_eq!(s.doc.check(&b2), Ok(None));
}

#[test]
fn only_excels_validation_kinds() {
    // No `weekdays`, no text `format` and no `text` kind.
    let mut s = Sheet::new();
    let saturday = Value::Literal(Literal::Date(20_764.0));
    let weekdays = rule(
        &mut s,
        &[
            ("allow", "date"),
            ("op", "greater"),
            ("value", "0"),
            ("weekdays", "TRUE"),
        ],
    );
    // `weekdays` is only stored: a Saturday passes.
    assert_eq!(passes(&mut s, weekdays, saturday), Ok(true));
    let email = rule(&mut s, &[("allow", "any"), ("format", "email")]);
    assert_eq!(passes(&mut s, email, Value::text("not an email")), Ok(true));
    // `text` is not one of Excel's kinds: an `allow` that isn't listed
    // doesn't fit, so it flags nothing (R146).
    let text = rule(&mut s, &[("allow", "text")]);
    assert_eq!(passes(&mut s, text, Value::text("x")), Ok(true));
}

#[test]
fn r146_fields_that_dont_fit_flag_nothing() {
    // Closed by R146: a misfit passes.
    let mut s = Sheet::new();
    let open = Ok(true);
    for fields in [
        vec![("allow", "sometimes")],
        vec![("op", "less")],
        vec![("allow", "whole")],
        vec![("allow", "whole"), ("op", "between"), ("min", "=$H$9/0"), ("max", "5")],
        vec![("allow", "whole"), ("op", "around"), ("value", "1")],
        vec![("allow", "whole"), ("op", "less"), ("value", "=$H$9/0")],
        vec![("allow", "whole"), ("op", "less"), ("value", "5"), ("required", "yes")],
        // A relative grid part: what is it measured from?
        vec![("allow", "whole"), ("op", "less"), ("value", "=H1")],
    ] {
        let id = rule(&mut s, &fields);
        assert_eq!(passes(&mut s, id, Value::number(1.0)), open, "{fields:?}");
    }
    let length = rule(&mut s, &[("allow", "text_length"), ("op", "less"), ("value", "3")]);
    assert_eq!(passes(&mut s, length, Value::number(12.0)), open);
}

/// A rule with `op` and whichever of `min` and `max` is given.
fn range(s: &mut Sheet, allow: &str, op: &str, min: Option<&str>, max: Option<&str>) -> ValidationId {
    let mut fields = vec![("allow", allow), ("op", op)];
    fields.extend(min.map(|min| ("min", min)));
    fields.extend(max.map(|max| ("max", max)));
    rule(s, &fields)
}

#[test]
fn r228_between_with_one_limit_checks_that_limit() {
    let mut s = Sheet::new();
    let at_least = range(&mut s, "whole", "between", Some("10"), None);
    assert_eq!(passes(&mut s, at_least, Value::number(9.0)), Ok(false));
    assert_eq!(passes(&mut s, at_least, Value::number(10.0)), Ok(true));
    assert_eq!(passes(&mut s, at_least, Value::number(1e9)), Ok(true));
    let at_most = range(&mut s, "whole", "between", None, Some("10"));
    assert_eq!(passes(&mut s, at_most, Value::number(-1e9)), Ok(true));
    assert_eq!(passes(&mut s, at_most, Value::number(10.0)), Ok(true));
    assert_eq!(passes(&mut s, at_most, Value::number(11.0)), Ok(false));
    // The kind is still checked on the open side.
    assert_eq!(passes(&mut s, at_most, Value::number(2.5)), Ok(false));
    assert_eq!(passes(&mut s, at_most, Value::text("2")), Ok(false));
}

#[test]
fn r228_between_with_no_limit_checks_the_kind_only() {
    let mut s = Sheet::new();
    for op in ["between", "not_between"] {
        let any_date = range(&mut s, "date", op, None, None);
        assert_eq!(
            passes(&mut s, any_date, Value::Literal(Literal::Date(20_764.0))),
            Ok(true),
            "{op}"
        );
        assert_eq!(passes(&mut s, any_date, Value::number(20_764.0)), Ok(false), "{op}");
        assert_eq!(passes(&mut s, any_date, Value::text("14 Nov 2024")), Ok(false), "{op}");
    }
}

#[test]
fn r228_not_between_with_one_limit_mirrors_between() {
    let mut s = Sheet::new();
    let below = range(&mut s, "decimal", "not_between", Some("10"), None);
    assert_eq!(passes(&mut s, below, Value::number(9.5)), Ok(true));
    assert_eq!(passes(&mut s, below, Value::number(10.0)), Ok(false));
    assert_eq!(passes(&mut s, below, Value::number(11.0)), Ok(false));
    let above = range(&mut s, "decimal", "not_between", None, Some("10"));
    assert_eq!(passes(&mut s, above, Value::number(10.5)), Ok(true));
    assert_eq!(passes(&mut s, above, Value::number(10.0)), Ok(false));
    assert_eq!(passes(&mut s, above, Value::number(9.0)), Ok(false));
}

#[test]
fn r228_an_empty_limit_is_no_limit_and_a_broken_one_is_still_open() {
    let mut s = Sheet::new();
    // A limit that is there and Empty, as a value or as a formula's answer.
    let h9 = s.at("H9");
    let mut object = Object::new();
    object.set("allow", word("whole")).unwrap();
    object.set("op", word("between")).unwrap();
    object.set("min", Slot::new(Value::Empty)).unwrap();
    object.set("max", s.slot("=$H$9", &h9)).unwrap();
    let id = s.doc.add_validation(object).unwrap();
    assert_eq!(passes(&mut s, id, Value::number(50.0)), Ok(true));
    s.doc.set_slot(&h9, number(10.0)).unwrap();
    assert_eq!(passes(&mut s, id, Value::number(50.0)), Ok(false));
    assert_eq!(passes(&mut s, id, Value::number(5.0)), Ok(true));
    // A limit that is an error is a misfit, which flags nothing (R146).
    let broken = range(&mut s, "whole", "between", Some("=$H$8/0"), Some("10"));
    assert_eq!(passes(&mut s, broken, Value::number(50.0)), Ok(true));
}

#[test]
fn r228_a_count_of_picks_takes_one_limit_too() {
    let mut s = Sheet::new();
    let options = List::from_slots([word("a"), word("b"), word("c")]).unwrap();
    let mut object = Object::new();
    object.set("allow", word("list")).unwrap();
    object.set("options", Slot::new(options.into())).unwrap();
    object.set("multiple", Slot::new(Value::boolean(true))).unwrap();
    object.set("op", word("between")).unwrap();
    object.set("max", number(2.0)).unwrap();
    let id = s.doc.add_validation(object).unwrap();
    let picks = |items: &[&str]| Value::from(List::from_slots(items.iter().map(|item| word(item))).unwrap());
    assert_eq!(passes(&mut s, id, picks(&["a", "b"])), Ok(true));
    assert_eq!(passes(&mut s, id, picks(&["a", "b", "c"])), Ok(false));
}

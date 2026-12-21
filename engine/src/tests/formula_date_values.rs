//! R206: native temporal storage, one-level mapping and exact error provenance.
use super::formula_math::{evaluate, number};
use super::wire::Page;
use crate::value::Reason;
use crate::*;

#[test]
fn r206_datetime_extracts_calendar_and_clock_without_timezone_or_serial_conversion() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    page.apply(vec![Operation::SetValue {
        at: page.cell(block, 0, 0),
        value: Value::Literal(Literal::DateTime(-1.0)),
    }]);
    for (formula, expected) in [
        ("=YEAR(A1)", 1969.0),
        ("=MONTH(A1)", 12.0),
        ("=DAY(A1)", 31.0),
        ("=HOUR(A1)", 23.0),
        ("=MINUTE(A1)", 59.0),
        ("=SECOND(A1)", 59.0),
        ("=DAYS(DATE(1970,1,1),A1)", 1.0),
    ] {
        number(&evaluate(&mut page, &at, formula), expected);
    }
    for value in [
        Value::Literal(Literal::Date(-719_163.0)),
        Value::Literal(Literal::Date(2_932_897.0)),
        Value::Literal(Literal::DateTime(-719_162.0 * 86_400_000.0 - 1.0)),
    ] {
        page.apply(vec![Operation::SetValue {
            at: page.cell(block, 0, 0),
            value,
        }]);
        assert_eq!(evaluate(&mut page, &at, "=YEAR(A1)").error_kind(), Some(ErrorKind::Num));
    }
}

#[test]
fn r206_every_date_function_preserves_list_and_array_shapes_including_empty_inputs() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    let calls = [
        "YEAR(A1)",
        "MONTH(A1)",
        "DAY(A1)",
        "HOUR(A1)",
        "MINUTE(A1)",
        "SECOND(A1)",
        "WEEKDAY(A1)",
        "WEEKNUM(A1)",
        "ISOWEEKNUM(A1)",
        "DAYS(A1,DATE(1970,1,1))",
        "EDATE(A1,1)",
        "EOMONTH(A1,1)",
        "DATEDIF(A1,DATE(2025,1,1),\"D\")",
        "DAYS360(A1,DATE(2025,1,1))",
        "YEARFRAC(A1,DATE(2025,1,1))",
        "NETWORKDAYS(A1,DATE(2025,1,1))",
        "NETWORKDAYS.INTL(A1,DATE(2025,1,1))",
        "WORKDAY(A1,1)",
        "WORKDAY.INTL(A1,1)",
    ];
    for input in [
        Value::from(List::new()),
        List::from_slots([Slot::new(Value::Literal(Literal::Date(0.0)))])
            .unwrap()
            .into(),
        Array::from_rows(vec![vec![Slot::new(Value::Literal(Literal::Date(0.0))); 2]; 2])
            .unwrap()
            .into(),
    ] {
        page.apply(vec![Operation::SetValue {
            at: page.cell(block, 0, 0),
            value: input.clone(),
        }]);
        for call in calls {
            let result = evaluate(&mut page, &at, &format!("={call}"));
            match (&input, result) {
                (Value::List(a), Value::List(b)) => assert_eq!(a.len(), b.len(), "{call}"),
                (Value::Array(a), Value::Array(b)) => {
                    assert_eq!((a.rows(), a.columns()), (b.rows(), b.columns()), "{call}")
                }
                (_, result) => panic!("{call}: {result:?}"),
            }
        }
    }
}

#[test]
fn r206_error_reasons_pass_through_date_controls_holiday_data_and_mapped_positions() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    let source = page.cell(block, 0, 0);
    let mut reason = Reason::new("date_rule_test");
    reason.argument = 7;
    let error = Value::error_because(ErrorKind::NotAvailable, &source, reason);
    page.apply(vec![Operation::SetValue {
        at: source.clone(),
        value: error.clone(),
    }]);
    for formula in [
        "=YEAR(A1)",
        "=DATE(A1,1,1)",
        "=EDATE(DATE(2024,1,1),A1)",
        "=DATEDIF(DATE(2024,1,1),DATE(2024,2,1),A1)",
        "=NETWORKDAYS(DATE(2024,1,1),DATE(2024,2,1),A1)",
        "=WORKDAY.INTL(DATE(2024,1,1),1,A1)",
    ] {
        let Value::Error(actual) = evaluate(&mut page, &at, formula) else {
            panic!("{formula}")
        };
        let Value::Error(expected) = &error else { unreachable!() };
        assert_eq!(actual.as_ref(), expected.as_ref(), "{formula}");
    }
    page.apply(vec![Operation::SetValue {
        at: source,
        value: List::from_slots([Slot::new(error.clone()), Slot::new(Value::Literal(Literal::Date(0.0)))])
            .unwrap()
            .into(),
    }]);
    let Value::List(items) = evaluate(&mut page, &at, "=YEAR(A1)") else {
        panic!("expected List")
    };
    let Value::Error(actual) = items.get(0).and_then(Slot::value).unwrap() else {
        panic!("expected error")
    };
    let Value::Error(expected) = error else { unreachable!() };
    assert_eq!(actual.as_ref(), expected.as_ref());
    number(items.get(1).and_then(Slot::value).unwrap(), 1970.0);
}

#[test]
fn r206_calendar_day_conversion_round_trips_a_gregorian_cycle_and_boundaries() {
    use crate::calendar::{MAX_DAY, MIN_DAY, civil, day, days_in_month, leap};
    for original in MIN_DAY..MIN_DAY + 146_097 {
        let (year, month, date) = civil(original);
        assert_eq!(day(year, month, date), original);
        assert!((1..=days_in_month(year, month)).contains(&date));
    }
    assert_eq!(civil(MIN_DAY), (1, 1, 1));
    assert_eq!(civil(MAX_DAY), (9999, 12, 31));
    assert_eq!(day(1970, 1, 1), 0);
    assert!(!leap(1900));
    assert!(leap(2000));
}

#[test]
fn r206_calendar_overflow_names_the_shift_argument() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[]);
    let at = p.cell(b, 0, 9);
    for formula in [
        "=EDATE(DATE(2024,1,1),1e9)",
        "=EOMONTH(DATE(2024,1,1),-1e9)",
        "=WORKDAY(DATE(2024,1,1),1e12)",
        "=WORKDAY.INTL(DATE(2024,1,1),-1e12,1)",
    ] {
        let Value::Error(error) = super::formula_math::evaluate(&mut p, &at, formula) else {
            panic!("{formula}: expected an error")
        };
        assert_eq!(error.kind, ErrorKind::Num, "{formula}");
        let reason = error.reason.as_ref().unwrap();
        assert_eq!(
            (reason.code.as_ref(), reason.argument),
            ("invalid_calendar_date", 2),
            "{formula}"
        );
    }
}

#[test]
fn r206_business_days_count_long_holiday_lists_in_log_time() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[]);
    let at = p.cell(b, 0, 9);
    let started = std::time::Instant::now();
    let value = super::formula_math::evaluate(
        &mut p,
        &at,
        "=WORKDAY(DATE(2024,1,1)+SEQUENCE(1000),50,DATE(2024,1,1)+SEQUENCE(20000))",
    );
    super::timing::within(started, 1000, "WORKDAY over 20,000 holidays");
    assert!(matches!(value, Value::Array(_)), "{value:?}");
    // Every later day is a holiday, so the answer lies past them all.
    let after = super::formula_math::evaluate(
        &mut p,
        &at,
        "=WORKDAY(DATE(2024,1,1),1,DATE(2024,1,1)+SEQUENCE(20000))=WORKDAY(DATE(2024,1,1)+20000,1)",
    );
    assert!(matches!(after, Value::Literal(Literal::Boolean(true))), "{after:?}");
}

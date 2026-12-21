//! R206: typed calendar functions through the normal engine request interface.
use super::formula_math::{evaluate, number};
use super::wire::Page;
use crate::*;

#[test]
fn r206_date_time_constructors_roll_components_and_keep_native_types() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    assert!(matches!(
        evaluate(&mut page, &at, "=DATE(1970,1,1)"),
        Value::Literal(Literal::Date(0.0))
    ));
    assert!(matches!(
        evaluate(&mut page, &at, "=TIME(25,61,61)"),
        Value::Literal(Literal::Time(7_321_000.0))
    ));
    for (formula, expected) in [
        ("=YEAR(DATE(26,1,1))", 26.0),
        ("=YEAR(DATE(2026,13,1))", 2027.0),
        ("=DAY(DATE(2026,3,0))", 28.0),
        ("=DAY(DATE(1900,3,0))", 28.0),
        ("=DAY(DATE(2000,3,0))", 29.0),
        ("=MONTH(DATE(2024,0,1))", 12.0),
        ("=YEAR(DATE(2026.9,1.9,1.9))", 2026.0),
        ("=HOUR(TIME(25,61,61))", 2.0),
        ("=MINUTE(TIME(25,61,61))", 2.0),
        ("=SECOND(TIME(25,61,61))", 1.0),
        ("=MINUTE(TIME(1,-1,0))", 59.0),
        ("=SECOND(TIME(0,1,-1))", 59.0),
        ("=HOUR(DATE(2024,1,1))", 0.0),
        ("=YEAR(EDATE(DATE(2024,1,31),-13))", 2022.0),
        ("=DAY(EDATE(DATE(2024,1,31),1))", 29.0),
        ("=DAY(EOMONTH(DATE(2024,1,1),1))", 29.0),
        ("=DAYS(DATE(2024,3,1),DATE(2024,2,28))", 2.0),
    ] {
        number(&evaluate(&mut page, &at, formula), expected);
    }
    for formula in [
        "=DATE(0,1,1)",
        "=DATE(10000,1,1)",
        "=DATE(9999,13,1)",
        "=DATE(1,1,0)",
        "=TIME(32768,0,0)",
        "=TIME(-1,0,0)",
        "=EDATE(DATE(1,1,1),-1)",
        "=EOMONTH(DATE(9999,12,1),1)",
    ] {
        assert_eq!(
            evaluate(&mut page, &at, formula).error_kind(),
            Some(ErrorKind::Num),
            "{formula}"
        );
    }
}

#[test]
fn r206_week_numbers_cover_every_mode_and_iso_year_boundaries() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    for (formula, expected) in [
        ("=WEEKDAY(DATE(2024,1,7))", 1.0),
        ("=WEEKDAY(DATE(2024,1,7),2)", 7.0),
        ("=WEEKDAY(DATE(2024,1,7),3)", 6.0),
        ("=WEEKDAY(DATE(2024,1,7),17)", 1.0),
        ("=WEEKNUM(DATE(2021,1,1))", 1.0),
        ("=WEEKNUM(DATE(2021,1,3),1)", 2.0),
        ("=WEEKNUM(DATE(2021,1,3),2)", 1.0),
        ("=WEEKNUM(DATE(2021,1,1),21)", 53.0),
        ("=ISOWEEKNUM(DATE(2021,1,1))", 53.0),
        ("=ISOWEEKNUM(DATE(2021,1,4))", 1.0),
        ("=ISOWEEKNUM(DATE(2018,12,31))", 1.0),
    ] {
        number(&evaluate(&mut page, &at, formula), expected);
    }
    for mode in 11..=17 {
        number(
            &evaluate(&mut page, &at, &format!("=WEEKDAY(DATE(2024,1,1),{mode})")),
            (18 - mode) as f64 % 7.0 + 1.0,
        );
        number(
            &evaluate(&mut page, &at, &format!("=WEEKNUM(DATE(2024,1,1),{mode})")),
            1.0,
        );
    }
    for formula in ["=WEEKDAY(DATE(2024,1,1),4)", "=WEEKNUM(DATE(2024,1,1),3)"] {
        assert_eq!(evaluate(&mut page, &at, formula).error_kind(), Some(ErrorKind::Num));
    }
}

#[test]
fn r206_date_differences_use_complete_periods_and_correct_month_remainders() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    for (unit, expected) in [
        ("Y", 1.0),
        ("M", 14.0),
        ("D", 437.0),
        ("YM", 2.0),
        ("YD", 72.0),
        ("MD", 12.0),
    ] {
        number(
            &evaluate(
                &mut page,
                &at,
                &format!("=DATEDIF(DATE(2020,1,15),DATE(2021,3,27),\"{unit}\")"),
            ),
            expected,
        );
    }
    number(
        &evaluate(&mut page, &at, "=DATEDIF(DATE(2021,1,31),DATE(2021,3,1),\"MD\")"),
        1.0,
    );
    number(
        &evaluate(&mut page, &at, "=DATEDIF(DATE(2021,1,31),DATE(2021,2,28),\"MD\")"),
        28.0,
    );
    number(
        &evaluate(&mut page, &at, "=DATEDIF(DATE(2020,2,29),DATE(2021,2,28),\"Y\")"),
        0.0,
    );
    for formula in [
        "=DATEDIF(DATE(2024,1,2),DATE(2024,1,1),\"D\")",
        "=DATEDIF(DATE(2024,1,1),DATE(2024,1,2),\"bad\")",
    ] {
        assert_eq!(evaluate(&mut page, &at, formula).error_kind(), Some(ErrorKind::Num));
    }
}

#[test]
fn r206_day_count_conventions_are_shared_and_distinguish_february_methods() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    for (formula, expected) in [
        ("=DAYS360(DATE(2023,2,28),DATE(2024,2,29))", 359.0),
        ("=DAYS360(DATE(2023,2,28),DATE(2024,2,29),TRUE)", 361.0),
        ("=DAYS360(DATE(2024,1,31),DATE(2024,3,31),FALSE)", 60.0),
        ("=YEARFRAC(DATE(2023,2,28),DATE(2024,2,29),0)", 1.0),
        ("=YEARFRAC(DATE(2024,1,1),DATE(2024,7,1),1)", 182.0 / 366.0),
        ("=YEARFRAC(DATE(2024,1,1),DATE(2024,7,1),2)", 182.0 / 360.0),
        ("=YEARFRAC(DATE(2024,7,1),DATE(2024,1,1),3)", 182.0 / 365.0),
        ("=YEARFRAC(DATE(2023,2,28),DATE(2024,2,29),4)", 361.0 / 360.0),
    ] {
        number(&evaluate(&mut page, &at, formula), expected);
    }
    assert_eq!(
        evaluate(&mut page, &at, "=YEARFRAC(DATE(2024,1,1),DATE(2024,1,2),5)").error_kind(),
        Some(ErrorKind::Num)
    );
}

#[test]
fn r206_workdays_read_holidays_whole_and_count_in_both_directions() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    for (formula, expected) in [
        ("=NETWORKDAYS(DATE(2024,1,1),DATE(2024,1,7))", 5.0),
        ("=NETWORKDAYS(DATE(2024,1,7),DATE(2024,1,1))", -5.0),
        ("=NETWORKDAYS(DATE(2024,1,1),DATE(2024,1,1))", 1.0),
        (
            "=NETWORKDAYS(DATE(2024,1,1),DATE(2024,1,7),VSTACK(DATE(2024,1,1),DATE(2024,1,1),DATE(2024,1,6)))",
            4.0,
        ),
        ("=NETWORKDAYS.INTL(DATE(2024,1,1),DATE(2024,1,7),11)", 6.0),
        ("=NETWORKDAYS.INTL(DATE(2024,1,1),DATE(2024,1,7),\"0000000\")", 7.0),
        ("=NETWORKDAYS.INTL(DATE(2024,1,1),DATE(2024,1,7),\"1111111\")", 0.0),
        ("=DAY(WORKDAY(DATE(2024,1,5),1))", 8.0),
        ("=DAY(WORKDAY(DATE(2024,1,8),-1))", 5.0),
        ("=DAY(WORKDAY(DATE(2024,1,6),0))", 6.0),
        ("=DAY(WORKDAY(DATE(2024,1,5),1,VSTACK(DATE(2024,1,8))))", 9.0),
        ("=DAY(WORKDAY.INTL(DATE(2024,1,5),1,\"0000000\"))", 6.0),
    ] {
        number(&evaluate(&mut page, &at, formula), expected);
    }
    for (formula, kind) in [
        ("=NETWORKDAYS(DATE(2024,1,1),DATE(2024,1,7),[45000])", ErrorKind::Value),
        ("=WORKDAY.INTL(DATE(2024,1,1),1,\"1111111\")", ErrorKind::Value),
        ("=NETWORKDAYS.INTL(DATE(2024,1,1),DATE(2024,1,7),8)", ErrorKind::Num),
        (
            "=NETWORKDAYS.INTL(DATE(2024,1,1),DATE(2024,1,7),\"00000xx\")",
            ErrorKind::Value,
        ),
        ("=WORKDAY(DATE(9999,12,31),1)", ErrorKind::Num),
    ] {
        assert_eq!(evaluate(&mut page, &at, formula).error_kind(), Some(kind), "{formula}");
    }
}

#[test]
fn r206_first_input_maps_one_level_and_settings_remain_scalar() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    page.apply(vec![Operation::SetValue {
        at: page.cell(block, 0, 0),
        value: List::from_slots([
            Slot::new(Value::Literal(Literal::Date(19_723.0))),
            Slot::new(Value::number(45000.0)),
            Slot::new(List::new().into()),
            Slot::new(Value::Literal(Literal::Date(20_089.0))),
        ])
        .unwrap()
        .into(),
    }]);
    let Value::List(items) = evaluate(&mut page, &at, "=YEAR(A1)") else {
        panic!("expected List")
    };
    assert_eq!(items.len(), 4);
    number(items.get(0).and_then(Slot::value).unwrap(), 2024.0);
    for index in [1, 2] {
        assert_eq!(
            items.get(index).and_then(Slot::value).unwrap().error_kind(),
            Some(ErrorKind::Value)
        );
    }
    number(items.get(3).and_then(Slot::value).unwrap(), 2025.0);
    assert!(
        matches!(evaluate(&mut page, &at, "=DATE({2024,2025},1,1)"), Value::Array(a) if a.rows()==1 && a.columns()==2)
    );
    assert!(matches!(evaluate(&mut page, &at, "=TIME([0,25],0,0)"), Value::List(_)));
    for formula in [
        "=YEAR(45000)",
        "=YEAR(TIME(1,0,0))",
        "=DATE(2024,TRUE,1)",
        "=DATE(2024,[1],1)",
        "=DAYS(DATE(2024,1,1),VSTACK(DATE(2024,1,2)))",
        "=DAYS360(DATE(2024,1,1),DATE(2024,1,2),1)",
        "=WEEKNUM(DATE(2024,1,1),TRUE)",
    ] {
        assert_eq!(
            evaluate(&mut page, &at, formula).error_kind(),
            Some(ErrorKind::Value),
            "{formula}"
        );
    }
    assert_eq!(
        evaluate(&mut page, &at, "=YEAR(NA())").error_kind(),
        Some(ErrorKind::NotAvailable)
    );
}

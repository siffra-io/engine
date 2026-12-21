//! R214/F1–F3: all 28 entry points share typed mapping and preserve errors.
use super::formula_math::{evaluate, number};
use super::wire::Page;
use crate::calendar::{DAY_MS, day};
use crate::value::Reason;
use crate::*;

const DATE_CALLS: &[&str] = &[
    "PRICE(A1,DATE(2028,6,15),.05,.06,100,2)",
    "YIELD(A1,DATE(2028,6,15),.05,96,100,2)",
    "DURATION(A1,DATE(2028,6,15),.05,.06,2)",
    "MDURATION(A1,DATE(2028,6,15),.05,.06,2)",
    "ACCRINT(A1,DATE(2024,6,15),DATE(2024,4,1),.05,1000,2)",
    "ACCRINTM(A1,DATE(2024,6,15),.05,1000)",
    "COUPDAYBS(A1,DATE(2028,6,15),2)",
    "COUPDAYS(A1,DATE(2028,6,15),2)",
    "COUPDAYSNC(A1,DATE(2028,6,15),2)",
    "COUPNCD(A1,DATE(2028,6,15),2)",
    "COUPNUM(A1,DATE(2028,6,15),2)",
    "COUPPCD(A1,DATE(2028,6,15),2)",
    "DISC(A1,DATE(2028,6,15),95,100)",
    "INTRATE(A1,DATE(2028,6,15),95,100)",
    "RECEIVED(A1,DATE(2028,6,15),100,.03)",
    "PRICEDISC(A1,DATE(2028,6,15),.03,100)",
    "PRICEMAT(A1,DATE(2028,6,15),DATE(2023,10,15),.05,.06)",
    "YIELDDISC(A1,DATE(2028,6,15),95,100)",
    "YIELDMAT(A1,DATE(2028,6,15),DATE(2023,10,15),.05,95)",
    "TBILLEQ(A1,DATE(2024,6,15),.05)",
    "TBILLPRICE(A1,DATE(2024,6,15),.05)",
    "TBILLYIELD(A1,DATE(2024,6,15),98)",
    "ODDFPRICE(A1,DATE(2028,6,15),DATE(2023,10,15),DATE(2024,6,15),.05,.06,100,2)",
    "ODDFYIELD(A1,DATE(2028,6,15),DATE(2023,10,15),DATE(2024,6,15),.05,96,100,2)",
    "ODDLPRICE(A1,DATE(2024,6,15),DATE(2023,10,15),.05,.06,100,2)",
    "ODDLYIELD(A1,DATE(2024,6,15),DATE(2023,10,15),.05,98,100,2)",
];

#[test]
fn r214_every_bond_maps_only_first_input_preserving_empty_singleton_and_array_shapes() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let b = page.grid("Sheet", &[]);
    let at = page.cell(b, 0, 9);
    let valid = Value::Literal(Literal::Date(day(2024, 2, 7) as f64));
    for calls in [
        DATE_CALLS,
        &[
            "AMORLINC(A1,DATE(2024,8,19),DATE(2024,12,31),300,1,.15)",
            "AMORDEGRC(A1,DATE(2024,8,19),DATE(2024,12,31),300,1,.15)",
        ],
    ] {
        let valid = if calls.len() == 2 {
            Value::number(2400.0)
        } else {
            valid.clone()
        };
        for input in [
            Value::from(List::new()),
            Value::from(Array::new(0, 2).unwrap()),
            List::from_slots([Slot::new(valid.clone())]).unwrap().into(),
            Array::from_rows(vec![vec![Slot::new(valid.clone()); 2]; 2])
                .unwrap()
                .into(),
        ] {
            page.apply(vec![Operation::SetValue {
                at: page.cell(b, 0, 0),
                value: input.clone(),
            }]);
            for call in calls {
                let result = evaluate(&mut page, &at, &format!("={call}"));
                match (&input, result) {
                    (Value::List(a), Value::List(b)) => assert_eq!(a.len(), b.len(), "{call}"),
                    (Value::Array(a), Value::Array(b)) => {
                        assert_eq!((a.rows(), a.columns()), (b.rows(), b.columns()), "{call}")
                    }
                    (_, value) => panic!("{call}: {value:?}"),
                }
            }
        }
    }
}

#[test]
fn r214_existing_error_reasons_survive_first_controls_and_nested_positions() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let b = page.grid("Sheet", &[]);
    let at = page.cell(b, 0, 9);
    let source = page.cell(b, 0, 0);
    let error = Value::error_because(ErrorKind::NotAvailable, &source, Reason::new("bond_source"));
    page.apply(vec![Operation::SetValue {
        at: source.clone(),
        value: error.clone(),
    }]);
    for call in DATE_CALLS.iter().copied().chain([
        "PRICE(DATE(2024,1,1),A1,.05,.06,100,2)",
        "PRICE(DATE(2024,1,1),DATE(2028,1,1),.05,A1,100,2)",
        "ACCRINT(DATE(2024,1,1),DATE(2024,7,1),DATE(2024,4,1),.05,1000,2,0,A1)",
        "AMORLINC(A1,DATE(2024,1,1),DATE(2024,12,31),0,1,.1)",
    ]) {
        let Value::Error(actual) = evaluate(&mut page, &at, &format!("={call}")) else {
            panic!("{call}")
        };
        let Value::Error(expected) = &error else { unreachable!() };
        assert_eq!(actual.as_ref(), expected.as_ref(), "{call}");
    }
    let input = List::from_slots([
        Slot::new(error.clone()),
        Slot::new(List::new().into()),
        Slot::new(Value::Literal(Literal::Date(day(2024, 1, 1) as f64))),
    ])
    .unwrap();
    page.apply(vec![Operation::SetValue {
        at: source,
        value: input.into(),
    }]);
    let Value::List(result) = evaluate(&mut page, &at, "=COUPNUM(A1,DATE(2026,1,1),2)") else {
        panic!("List")
    };
    let Value::Error(actual) = result.get(0).and_then(Slot::value).unwrap() else {
        panic!("Error")
    };
    let Value::Error(expected) = &error else { unreachable!() };
    assert_eq!(actual.as_ref(), expected.as_ref());
    assert_eq!(
        result.get(1).and_then(Slot::value).unwrap().error_kind(),
        Some(ErrorKind::Value)
    );
    number(result.get(2).and_then(Slot::value).unwrap(), 4.0);
}

#[test]
fn r214_datetime_dates_truncate_calendar_day_without_serial_coercion() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let b = page.grid("Sheet", &[]);
    let at = page.cell(b, 0, 9);
    page.apply(vec![Operation::SetValue {
        at: page.cell(b, 0, 0),
        value: Value::Literal(Literal::DateTime(day(2024, 1, 1) as f64 * DAY_MS + 12345.0)),
    }]);
    number(&evaluate(&mut page, &at, "=COUPNUM(A1,DATE(2026,1,1),2)"), 4.0);
    assert_eq!(
        evaluate(&mut page, &at, "=PRICE(TIME(12,0,0),DATE(2026,1,1),.05,.06,100,2)").error_kind(),
        Some(ErrorKind::Value)
    );
}

//! R190: typed engineering functions through normal engine requests.
use super::formula_math::{evaluate, number};
use super::wire::Page;
use crate::*;

#[test]
fn r190_fixed_width_radix_preserves_negative_bits_and_typed_controls() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    for (formula, expected) in [
        ("=DEC2BIN(-1)", "1111111111"),
        ("=DEC2OCT(-1)", "7777777777"),
        ("=DEC2HEX(-1)", "FFFFFFFFFF"),
        ("=DEC2HEX(31,6)", "00001F"),
        ("=BIN2HEX(\"1111111111\")", "FFFFFFFFFF"),
        ("=HEX2BIN(\"FFFFFFFFFF\")", "1111111111"),
        ("=OCT2HEX(\"7777777777\")", "FFFFFFFFFF"),
        ("=HEX2OCT(\"FFFFFFFFFF\")", "7777777777"),
        ("=BIN2OCT(\"1111111111\")", "7777777777"),
        ("=OCT2BIN(\"7777777777\")", "1111111111"),
    ] {
        assert!(
            matches!(evaluate(&mut page,&at,formula),Value::Literal(Literal::Text(t)) if t.as_ref()==expected),
            "{formula}"
        );
    }
    for name in ["BIN2DEC", "OCT2DEC", "HEX2DEC"] {
        number(
            &evaluate(&mut page, &at, &format!("={name}(\"10\")")),
            if name == "BIN2DEC" {
                2.0
            } else if name == "OCT2DEC" {
                8.0
            } else {
                16.0
            },
        );
        assert_eq!(
            evaluate(&mut page, &at, &format!("={name}(10)")).error_kind(),
            Some(ErrorKind::Value)
        );
    }
    for formula in [
        "=DEC2BIN(512)",
        "=DEC2BIN(-513)",
        "=HEX2BIN(\"200\")",
        "=DEC2HEX(255,1)",
    ] {
        assert_eq!(
            evaluate(&mut page, &at, formula).error_kind(),
            Some(ErrorKind::Num),
            "{formula}"
        );
    }
}

#[test]
fn r190_bit_operations_and_numeric_comparisons_use_bounded_numbers() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    for (formula, expected) in [
        ("=BITAND(5,3)", 1.0),
        ("=BITOR(5,3)", 7.0),
        ("=BITXOR(5,3)", 6.0),
        ("=BITLSHIFT(3,2)", 12.0),
        ("=BITRSHIFT(13,2)", 3.0),
        ("=BITLSHIFT(16,-2)", 4.0),
        ("=BITRSHIFT(3,-2)", 12.0),
        ("=DELTA(1,1)", 1.0),
        ("=DELTA(1)", 0.0),
        ("=GESTEP(-1)", 0.0),
        ("=GESTEP(2,1)", 1.0),
    ] {
        number(&evaluate(&mut page, &at, formula), expected);
    }
    for formula in [
        "=BITAND(1.5,1)",
        "=BITOR(-1,0)",
        "=BITXOR(281474976710656,1)",
        "=BITLSHIFT(1,48)",
        "=BITRSHIFT(1,54)",
    ] {
        assert_eq!(
            evaluate(&mut page, &at, formula).error_kind(),
            Some(ErrorKind::Num),
            "{formula}"
        );
    }
    for formula in [
        "=BITAND(1,[2,3])",
        "=GESTEP(1,TRUE)",
        "=BITOR(\"1\",2)",
        "=CONVERT(1,[\"m\"],\"cm\")",
    ] {
        assert_eq!(
            evaluate(&mut page, &at, formula).error_kind(),
            Some(ErrorKind::Value),
            "{formula}"
        );
    }
}

#[test]
fn r190_conversion_handles_dimensions_prefixes_offsets_and_case() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    for (formula, expected) in [
        ("=CONVERT(1,\"km\",\"m\")", 1000.0),
        ("=CONVERT(1,\"cm2\",\"m2\")", 0.0001),
        ("=CONVERT(1,\"mm3\",\"m3\")", 1e-9),
        ("=CONVERT(1,\"kibyte\",\"bit\")", 8192.0),
        ("=CONVERT(68,\"F\",\"C\")", 20.0),
        ("=CONVERT(1,\"lbm\",\"kg\")", 0.45359237),
    ] {
        let value = evaluate(&mut page, &at, formula);
        assert!(
            matches!(value,Value::Literal(Literal::Number(n)) if (n-expected).abs() < expected.abs()*1e-12+1e-12),
            "{formula}: {value:?}"
        );
    }
    for formula in [
        "=CONVERT(1,\"m\",\"s\")",
        "=CONVERT(1,\"m\",\"M\")",
        "=CONVERT(1,\"unknown\",\"m\")",
    ] {
        assert_eq!(
            evaluate(&mut page, &at, formula).error_kind(),
            Some(ErrorKind::NotAvailable),
            "{formula}"
        );
    }
    for (formula, expected) in [
        ("=CONVERT(32,\"F\",\"C\")", 0.0),
        ("=CONVERT(68,\"F\",\"C\")", 20.0),
        ("=CONVERT(273.15,\"K\",\"C\")", 0.0),
        ("=CONVERT(-273.15,\"C\",\"K\")", 0.0),
        ("=CONVERT(273150,\"mK\",\"C\")", 0.0),
        ("=CONVERT(0,\"F\",\"fah\")", 0.0),
    ] {
        number(&evaluate(&mut page, &at, formula), expected);
    }
}

#[test]
fn r190_first_argument_maps_one_level_and_dependencies_follow_edits_and_undo() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[(0, 0, "1"), (1, 0, "2")]);
    let at = page.cell(block, 0, 8);
    let mut list = List::new();
    list.push(Slot::new(Value::number(1.0))).unwrap();
    list.push(Slot::new(List::new().into())).unwrap();
    list.push(Slot::new(evaluate(&mut page, &at, "=NA()"))).unwrap();
    page.apply(vec![Operation::SetValue {
        at: page.cell(block, 2, 0),
        value: list.into(),
    }]);
    let Value::List(values) = evaluate(&mut page, &at, "=DEC2HEX(A3)") else {
        panic!("List")
    };
    assert_eq!(values.len(), 3);
    assert_eq!(
        values.get(1).and_then(Slot::value).unwrap().error_kind(),
        Some(ErrorKind::Value)
    );
    assert_eq!(
        values.get(2).and_then(Slot::value).unwrap().error_kind(),
        Some(ErrorKind::NotAvailable)
    );
    page.apply(vec![Operation::SetFormula {
        at: page.cell(block, 0, 2),
        text: "=CONVERT(A1:A2,\"m\",\"cm\")".into(),
    }]);
    let Value::Array(values) = evaluate(&mut page, &at, "=C1") else {
        panic!("Array")
    };
    assert_eq!((values.rows(), values.columns()), (2, 1));
    number(values.get(0, 0).and_then(Slot::value).unwrap(), 100.0);
    assert!(evaluate(&mut page, &at, "=C2").is_empty());
    let changed = page.apply(vec![Operation::SetValue {
        at: page.cell(block, 0, 0),
        value: Value::number(3.0),
    }]);
    let Value::Array(values) = evaluate(&mut page, &at, "=C1") else {
        panic!("Array")
    };
    number(values.get(0, 0).and_then(Slot::value).unwrap(), 300.0);
    assert!(matches!(page.send(Request::Undo(changed.record)), Reply::Undo(Ok(_))));
    let Value::Array(values) = evaluate(&mut page, &at, "=C1") else {
        panic!("Array")
    };
    number(values.get(0, 0).and_then(Slot::value).unwrap(), 100.0);
}

#[test]
fn r191_bit_shifts_reject_outside_limits_even_when_excel_returns_zero() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    for formula in [
        "=BITLSHIFT(1,53)",
        "=BITLSHIFT(0,54)",
        "=BITRSHIFT(1,-53)",
        "=BITRSHIFT(0,-54)",
    ] {
        assert_eq!(
            evaluate(&mut page, &at, formula).error_kind(),
            Some(ErrorKind::Num),
            "{formula}"
        );
    }
    number(&evaluate(&mut page, &at, "=BITLSHIFT(0,53)"), 0.0);
    number(&evaluate(&mut page, &at, "=BITRSHIFT(1,53)"), 0.0);
}

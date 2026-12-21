//! R174: combinatorics, integer reductions and explicit conversion contracts.
use super::formula_math::{evaluate, number};
use super::wire::Page;
use crate::*;

#[test]
fn r174_combinatorics_and_reductions_keep_scalar_controls_and_numeric_domains() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    for (text, n) in [
        ("=FACT(5.9)", 120.0),
        ("=FACTDOUBLE(7)", 105.0),
        ("=COMBIN(5,2)", 10.0),
        ("=COMBINA(5,2)", 15.0),
        ("=PERMUT(5,2)", 20.0),
        ("=PERMUTATIONA(5,2)", 25.0),
        ("=GCD([12,18],24)", 6.0),
        ("=LCM([4,6],8)", 24.0),
        ("=MULTINOMIAL([2,3],4)", 1260.0),
        ("=MULTINOMIAL(A1:A3)", 1.0),
        ("=GCD(1e20,3)", 1.0),
    ] {
        number(&evaluate(&mut page, &at, text), n);
    }
    for (text, kind) in [
        ("=FACT(-0.1)", ErrorKind::Num),
        ("=FACT(171)", ErrorKind::Num),
        ("=GCD(-0.5,2)", ErrorKind::Num),
        ("=LCM([2,TRUE])", ErrorKind::Value),
        ("=COMBIN(5,[1,2])", ErrorKind::Value),
        ("=ATAN2(1,[1,2])", ErrorKind::Value),
        ("=PERMUT(3,4)", ErrorKind::Num),
    ] {
        assert_eq!(evaluate(&mut page, &at, text).error_kind(), Some(kind), "{text}");
    }
    let Value::List(result) = evaluate(&mut page, &at, "=COMBIN([5,6],2)") else {
        panic!("List")
    };
    number(result.get(0).and_then(Slot::value).unwrap(), 10.0);
    number(result.get(1).and_then(Slot::value).unwrap(), 15.0);
}

#[test]
fn r174_numeral_functions_are_explicit_typed_conversions() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    for (text, expected) in [
        ("=BASE(255,16)", "FF"),
        ("=BASE(31,16,6)", "00001F"),
        ("=ROMAN(499,0)", "CDXCIX"),
        ("=ROMAN(499,1)", "LDVLIV"),
        ("=ROMAN(499,2)", "XDIX"),
        ("=ROMAN(499,3)", "VDIV"),
        ("=ROMAN(499,4)", "ID"),
    ] {
        assert!(
            matches!(evaluate(&mut page,&at,text),Value::Literal(Literal::Text(actual)) if actual.as_ref()==expected),
            "{text}"
        );
    }
    for (text, n) in [
        ("=DECIMAL(\"fF\",16)", 255.0),
        ("=ARABIC(\"MCMXCIX\")", 1999.0),
        ("=ARABIC(\"ID\")", 499.0),
        ("=ARABIC(\"IIV\")", 3.0),
        ("=ARABIC(\" -xiv \")", -14.0),
    ] {
        number(&evaluate(&mut page, &at, text), n);
    }
    for text in [
        "=DECIMAL(101,2)",
        "=ARABIC(14)",
        "=ARABIC(\"hello\")",
        "=ROMAN(499,TRUE)",
        "=BASE(3,TRUE)",
        "=BASE(\"wrong\",1)",
        "=DECIMAL(123,1)",
    ] {
        assert_eq!(
            evaluate(&mut page, &at, text).error_kind(),
            Some(ErrorKind::Value),
            "{text}"
        );
    }
    for text in ["=DECIMAL(\"F\",2)", "=DECIMAL(\"-FF\",16)", "=DECIMAL(\"1\",1)"] {
        assert_eq!(
            evaluate(&mut page, &at, text).error_kind(),
            Some(ErrorKind::Num),
            "{text}"
        );
    }
    assert_eq!(
        evaluate(&mut page, &at, "=ROMAN(4000)").error_kind(),
        Some(ErrorKind::Value)
    );
}

#[test]
fn r174_parser_whitespace_prefixes_and_fractional_boundaries_match_the_captures() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let b = page.grid("Sheet", &[]);
    let at = page.cell(b, 0, 8);
    page.apply(vec![
        Operation::SetValue {
            at: page.cell(b, 0, 0),
            value: Value::text("\tXIV\t"),
        },
        Operation::SetValue {
            at: page.cell(b, 1, 0),
            value: Value::text("\tFF"),
        },
        Operation::SetValue {
            at: page.cell(b, 2, 0),
            value: Value::text(&"0".repeat(256)),
        },
    ]);
    for (text, n) in [
        ("=ARABIC(A1)", 14.0),
        ("=DECIMAL(A2,16)", 255.0),
        ("=DECIMAL(\"0xFF\",16)", 255.0),
    ] {
        number(&evaluate(&mut page, &at, text), n);
    }
    assert!(
        matches!(evaluate(&mut page,&at,"=BASE(10,2,255.9)"),Value::Literal(Literal::Text(t))if t.len()==255&&t.ends_with("1010"))
    );
    assert_eq!(
        evaluate(&mut page, &at, "=FACTDOUBLE(-1.9)").error_kind(),
        Some(ErrorKind::Num)
    );
    assert_eq!(
        evaluate(&mut page, &at, "=DECIMAL(A3,2)").error_kind(),
        Some(ErrorKind::Value)
    );
}

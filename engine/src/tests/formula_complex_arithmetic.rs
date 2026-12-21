//! R215: independently derived exact-IEEE multiplication and division regressions.
use super::formula_math::evaluate;
use super::wire::Page;
use crate::*;

#[test]
fn r215_complex_arithmetic_preserves_each_component_until_final_rounding() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    // Each constant is derived with Fraction.from_float on the parsed inputs,
    // exact integer rational operations, and one final binary64 rounding.
    // Proof fractions and rounding bits are retained beside the capture audit.
    for (formula, expected) in [
        ("=IMPRODUCT(\"1.7e308+6e307i\",\"1.1+0.2i\")", "1.75E+308+1E+308i"),
        ("=IMPRODUCT(\"1.1+0.2i\",\"1.7e308+6e307i\")", "1.75E+308+1E+308i"),
        ("=IMPRODUCT(\"1.7e308-6e+307i\",\"1.1-0.2i\")", "1.75E+308-1E+308i"),
        ("=IMPRODUCT(\"6e307+1.7e308i\",\"-0.2-1.1i\")", "1.75E+308-1E+308i"),
        (
            "=IMPRODUCT(\"1e-200+1e-200i\",\"1.4e-124-1.4e-124i\")",
            "4.94065645841247E-324",
        ),
        (
            "=IMPRODUCT(\"1.4e-124-1.4e-124i\",\"1e-200+1e-200i\")",
            "4.94065645841247E-324",
        ),
        (
            "=IMPRODUCT(\"1e-200-1e-200i\",\"1.4e-124+1.4e-124i\")",
            "4.94065645841247E-324",
        ),
        (
            "=IMPRODUCT(\"1.2e-162+1.2e-162i\",\"1.2e-162+1.2e-162i\")",
            "4.94065645841247E-324i",
        ),
        (
            "=IMPRODUCT(\"1.2e-162-1.2e-162i\",\"1.2e-162-1.2e-162i\")",
            "-4.94065645841247E-324i",
        ),
        (
            "=IMPRODUCT(\"1.2e-162+1.2e-162i\",\"-1.2e-162-1.2e-162i\")",
            "-4.94065645841247E-324i",
        ),
        (
            "=IMPRODUCT(\"1.0000000000000002+1i\",\"1.0000000000000002+1.0000000000000004i\")",
            "4.93038065763132E-32+2i",
        ),
        (
            "=IMPRODUCT(\"1.0000000000000002+1.0000000000000004i\",\"1.0000000000000002+1i\")",
            "4.93038065763132E-32+2i",
        ),
        (
            "=IMPRODUCT(\"1.0000000000000002-1.0i\",\"1.0000000000000002-1.0000000000000004i\")",
            "4.93038065763132E-32-2i",
        ),
        (
            "=IMPRODUCT(\"1+1.0000000000000002i\",\"-1.0000000000000004-1.0000000000000002i\")",
            "4.93038065763132E-32-2i",
        ),
        (
            "=IMPRODUCT(\"2.2227587494850775e-162+5e-324i\",\"1.1113793747425387e-162-5e-324i\")",
            "4.94065645841247E-324",
        ),
        (
            "=IMPRODUCT(\"1.1113793747425387e-162-5e-324i\",\"2.2227587494850775e-162+5e-324i\")",
            "4.94065645841247E-324",
        ),
        (
            "=IMPRODUCT(\"2.2227587494850775e-162-5e-324i\",\"1.1113793747425387e-162+5e-324i\")",
            "4.94065645841247E-324",
        ),
        (
            "=IMPRODUCT(\"5e-324+2.2227587494850775e-162i\",\"5e-324-1.1113793747425387e-162i\")",
            "4.94065645841247E-324",
        ),
        (
            "=IMPRODUCT(\"2.2227587494850775e-162+5e-324i\",\"1.1113793747425387e-162+5e-324i\")",
            "0",
        ),
        (
            "=IMPRODUCT(\"1.1113793747425387e-162+5e-324i\",\"2.2227587494850775e-162+5e-324i\")",
            "0",
        ),
        (
            "=IMPRODUCT(\"2.2227587494850775e-162-5e-324i\",\"1.1113793747425387e-162-5e-324i\")",
            "0",
        ),
        (
            "=IMPRODUCT(\"5e-324+2.2227587494850775e-162i\",\"-5e-324-1.1113793747425387e-162i\")",
            "0",
        ),
        (
            "=IMPRODUCT(\"6.668276248455232e-162+0i\",\"1.1113793747425387e-162+0i\")",
            "9.88131291682493E-324",
        ),
        (
            "=IMPRODUCT(\"1.1113793747425387e-162+0i\",\"6.668276248455232e-162+0i\")",
            "9.88131291682493E-324",
        ),
        (
            "=IMPRODUCT(\"6.668276248455232e-162-0.0i\",\"1.1113793747425387e-162-0.0i\")",
            "9.88131291682493E-324",
        ),
        (
            "=IMPRODUCT(\"0+6.668276248455232e-162i\",\"-0.0-1.1113793747425387e-162i\")",
            "9.88131291682493E-324",
        ),
        (
            "=IMPRODUCT(\"2.2227587494850775e-162+0i\",\"1.1113793747425387e-162+0i\")",
            "0",
        ),
        (
            "=IMPRODUCT(\"1.1113793747425387e-162+0i\",\"2.2227587494850775e-162+0i\")",
            "0",
        ),
        (
            "=IMPRODUCT(\"2.2227587494850775e-162-0.0i\",\"1.1113793747425387e-162-0.0i\")",
            "0",
        ),
        (
            "=IMPRODUCT(\"0+2.2227587494850775e-162i\",\"-0.0-1.1113793747425387e-162i\")",
            "0",
        ),
        ("=IMDIV(\"1e308+1e-100i\",\"1e208+0i\")", "1E+100+1E-308i"),
        ("=IMDIV(\"1e308-1e-100i\",\"1e208-0.0i\")", "1E+100-1E-308i"),
        ("=IMDIV(\"1e-100+1e308i\",\"0+1e208i\")", "1E+100-1E-308i"),
        ("=IMDIV(\"1e-100+1e308i\",\"1e208+0i\")", "1E-308+1E+100i"),
        ("=IMDIV(\"1e-100-1e+308i\",\"1e208-0.0i\")", "1E-308-1E+100i"),
        ("=IMDIV(\"1e308+1e-100i\",\"0+1e208i\")", "1E-308-1E+100i"),
        ("=IMDIV(\"1e100+1e-300i\",\"1e-8+0i\")", "1E+108+1E-292i"),
        ("=IMDIV(\"1e100-1e-300i\",\"1e-8-0.0i\")", "1E+108-1E-292i"),
        ("=IMDIV(\"1e-300+1e100i\",\"0+1e-8i\")", "1E+108-1E-292i"),
        ("=IMDIV(\"1e308+1e-100i\",\"1e208+1.5e-200i\")", "1E+100-5E-309i"),
        ("=IMDIV(\"1e308-1e-100i\",\"1e208-1.5e-200i\")", "1E+100+5E-309i"),
        ("=IMDIV(\"1e-100+1e308i\",\"1.5e-200+1e208i\")", "1E+100+5E-309i"),
        ("=IMDIV(\"1e-300+1e100i\",\"1e-8+1e-308i\")", "1E-192+1E+108i"),
        ("=IMDIV(\"1e-300-1e+100i\",\"1e-8-1e-308i\")", "1E-192-1E+108i"),
        ("=IMDIV(\"1e100+1e-300i\",\"1e-308+1e-8i\")", "1E-192-1E+108i"),
        ("=IMDIV(\"5e-324+5e-324i\",\"2+5e-324i\")", "4.94065645841247E-324"),
        ("=IMDIV(\"5e-324-5e-324i\",\"2-5e-324i\")", "4.94065645841247E-324"),
        ("=IMDIV(\"5e-324+5e-324i\",\"5e-324+2i\")", "4.94065645841247E-324"),
        ("=IMDIV(\"5e-324+0i\",\"2+0i\")", "0"),
        ("=IMDIV(\"5e-324-0.0i\",\"2-0.0i\")", "0"),
        ("=IMDIV(\"0+5e-324i\",\"0+2i\")", "0"),
        (
            "=IMDIV(\"5e-324+0i\",\"1.9999999999999998+0i\")",
            "4.94065645841247E-324",
        ),
        (
            "=IMDIV(\"5e-324-0.0i\",\"1.9999999999999998-0.0i\")",
            "4.94065645841247E-324",
        ),
        (
            "=IMDIV(\"0+5e-324i\",\"0+1.9999999999999998i\")",
            "4.94065645841247E-324",
        ),
        ("=IMDIV(\"5e-324+0i\",\"2.0000000000000004+0i\")", "0"),
        ("=IMDIV(\"5e-324-0.0i\",\"2.0000000000000004-0.0i\")", "0"),
        ("=IMDIV(\"0+5e-324i\",\"0+2.0000000000000004i\")", "0"),
        ("=IMPOWER(\"1.2e-162+1.2e-162i\",2)", "4.94065645841247E-324i"),
        ("=IMPOWER(\"1.2e-162-1.2e-162i\",2)", "-4.94065645841247E-324i"),
    ] {
        let result = evaluate(&mut page, &at, formula);
        assert!(
            matches!(&result,Value::Literal(Literal::Text(t)) if t.as_ref()==expected),
            "{formula}: {result:?}, wanted {expected}"
        );
    }
}

#[test]
fn r215_complex_reductions_scale_past_intermediate_overflow() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    // Only a final result outside binary64 is #NUM!; a partial sum or product
    // that leaves the range and comes back keeps its exact binary exponent.
    for (formula, expected) in [
        ("=IMSUM(\"1e308\",\"1e308\",\"-1e308\")", "1E+308"),
        ("=IMSUM(\"1e308i\",\"1e308i\",\"-1e308i\")", "1E+308i"),
        (
            "=IMSUM(\"1e308+1i\",\"1.5e308-1e308i\",\"-1.7e308\",\"-1e308i\",\"1.7e308i\")",
            "8E+307-3E+307i",
        ),
        (
            "=IMSUM(\"1.7e308\",\"1.7e308\",\"-1.7e308\",\"1e-300\",\"-1.7e308\")",
            "1E-300",
        ),
        (
            "=IMSUM(\"1e308\",\"1e308\",\"-1e308\",\"-1e308\",\"5e-324\")",
            "4.94065645841247E-324",
        ),
        ("=IMSUM(\"1+2i\",\"3-4i\")", "4-2i"),
        ("=IMPRODUCT(\"1e200\",\"1e200\",\"1e-200\")", "1E+200"),
        ("=IMPRODUCT(\"1e-200\",\"1e-200\",\"1e200\")", "1E-200"),
        ("=IMPRODUCT(\"1e-300\",\"1e-300\",\"1e300\",\"1e300\")", "1"),
        ("=IMPRODUCT(\"1e200+1e200i\",\"1e200\",\"1e-200\")", "1E+200+1E+200i"),
        ("=IMPRODUCT(\"1e200i\",\"1e200i\",\"1e-200\")", "-1E+200"),
        (
            "=IMPRODUCT(\"1e200+1e-200i\",\"1e200+1e-200i\",\"1e-200\")",
            "1E+200+2E-200i",
        ),
        ("=IMPRODUCT(\"1e200\",\"1e200\",\"0\")", "0"),
        ("=IMPRODUCT(\"0\",\"1e300\",\"1e300\",\"1e300\")", "0"),
        ("=IMPRODUCT(\"1e300+1e300i\",\"1e300\",\"1e300\",\"0+0i\")", "0"),
        (
            "=IMPRODUCT(\"1e300\",\"1e300\",\"1e-300\",\"1e-300\",\"0\",\"1e300\")",
            "0",
        ),
    ] {
        let result = evaluate(&mut page, &at, formula);
        assert!(
            matches!(&result,Value::Literal(Literal::Text(t)) if t.as_ref()==expected),
            "{formula}: {result:?}, wanted {expected}"
        );
    }
    for formula in [
        "=IMSUM(\"1e308\",\"1e308\")",
        "=IMSUM(\"1e308\",\"1e308\",\"-1e300\")",
        "=IMSUM(\"1e308i\",\"1e308i\",\"1\")",
        "=IMPRODUCT(\"1e200\",\"1e200\")",
        "=IMPRODUCT(\"1e200\",\"1e200\",\"1e-10\")",
        "=IMPRODUCT(\"1e200+1e200i\",\"1e200\",\"1e-10\")",
    ] {
        assert_eq!(
            evaluate(&mut page, &at, formula).error_kind(),
            Some(ErrorKind::Num),
            "{formula}"
        );
    }
}

#[test]
fn r215_huge_integer_powers_stop_at_overflow_and_axes_cycle_by_four() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    for (formula, expected) in [
        ("=IMPOWER(\"i\",1e308)", "1"),
        ("=IMPOWER(\"i\",4e15+1)", "i"),
        ("=IMPOWER(\"-i\",4e15+3)", "i"),
        ("=IMPOWER(\"-1\",-4e15-2)", "1"),
        ("=IMPOWER(\"j\",-3)", "j"),
    ] {
        let value = evaluate(&mut page, &at, formula);
        assert!(
            matches!(&value, Value::Literal(Literal::Text(t)) if t.as_ref() == expected),
            "{formula}: {value:?}"
        );
    }
    assert_eq!(
        evaluate(&mut page, &at, "=IMPOWER(\"1+i\",1e308)").error_kind(),
        Some(ErrorKind::Num)
    );
    let started = std::time::Instant::now();
    let Value::Array(many) = evaluate(&mut page, &at, "=IMPOWER(COMPLEX(SEQUENCE(50000),1),1e308)") else {
        panic!("expected an Array")
    };
    super::timing::within(started, 500, "IMPOWER over 50,000 numbers");
    assert_eq!(
        many.get(49_999, 0).and_then(Slot::value).unwrap().error_kind(),
        Some(ErrorKind::Num)
    );
}

#[test]
fn r215_logarithm_keeps_its_digits_near_the_unit_circle() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let at = page.cell(block, 0, 8);
    // ln|0.99999999 + 0.000141421356i| from 50-digit arithmetic.
    let Value::Literal(Literal::Number(n)) =
        evaluate(&mut page, &at, "=IMREAL(IMLN(COMPLEX(0.99999999,0.000141421356)))")
    else {
        panic!()
    };
    let expected = -3.380822608836851e-17;
    assert!(((n - expected) / expected).abs() < 1e-13, "{n} vs {expected}");
}

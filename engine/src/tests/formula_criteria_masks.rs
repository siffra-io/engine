//! R167: authored row masks are independent oracles for typed criteria.

use super::wire::Page;
use crate::*;

#[test]
fn r167_typed_criteria_match_authored_row_masks_across_all_eight_functions() {
    let mut page = Page::with_functions(crate::shapes::shaped());
    let block = page.grid("Sheet", &[]);
    let values = [
        Value::Empty,
        Value::number(0.0),
        Value::number(1.0),
        Value::number(-1.0),
        Value::text("0"),
        Value::text("1"),
        Value::text("01"),
        Value::text("1.0"),
        Value::text("2"),
        Value::text("word"),
        Value::text("WORD"),
        Value::text(""),
        Value::boolean(false),
        Value::boolean(true),
        Value::text("a*b"),
        Value::text("a?b"),
        Value::text("a~b"),
        Value::text("é"),
        Value::text("猫"),
        Value::text("😃"),
        Value::text(" 1"),
        Value::text("1 "),
    ];
    let mut operations = Vec::new();
    for (row, value) in values.into_iter().enumerate() {
        operations.push(Operation::SetValue {
            at: page.cell(block, row as u32, 0),
            value,
        });
        operations.push(Operation::SetValue {
            at: page.cell(block, row as u32, 1),
            value: Value::number(2_f64.powi(row as i32)),
        });
    }
    page.apply(operations);
    // These literal masks describe which authored input rows qualify, not how to match them.
    let cases: &[(&str, &[usize])] = &[
        ("0", &[1]),
        ("1", &[2]),
        ("TRUE", &[13]),
        ("FALSE", &[12]),
        ("\"\"", &[11]),
        ("\"0\"", &[4]),
        ("\"1\"", &[5]),
        ("\"01\"", &[6]),
        ("\"1.0\"", &[7]),
        ("\"=0\"", &[1]),
        ("\"=1\"", &[2]),
        ("\">0\"", &[2]),
        ("\">=0\"", &[1, 2]),
        ("\"<0\"", &[3]),
        ("\"<=0\"", &[1, 3]),
        ("\">1\"", &[]),
        ("\"word\"", &[9, 10]),
        ("\"WORD\"", &[9, 10]),
        ("\">word\"", &[17, 18, 19]),
        ("\"*\"", &[4, 5, 6, 7, 8, 9, 10, 11, 14, 15, 16, 17, 18, 19, 20, 21]),
        ("\"?\"", &[4, 5, 8, 17, 18]),
        ("\"??\"", &[6, 19, 20, 21]),
        ("\"w*\"", &[9, 10]),
        ("\"*o*\"", &[9, 10]),
        ("\"a~*b\"", &[14]),
        ("\"a~?b\"", &[15]),
        ("\"a~~b\"", &[16]),
        ("\"a~b\"", &[16]),
        ("\"É\"", &[17]),
        ("\"#N/A\"", &[]),
        ("\"TRUE\"", &[]),
        ("\"=TRUE\"", &[]),
        ("\"+1\"", &[]),
        ("\"=+1\"", &[2]),
        ("\"=1e0\"", &[2]),
        ("E20", &[0]),
        ("\"=\"", &[11]),
        ("\"<>*\"", &[0, 1, 2, 3, 12, 13]),
        (
            "\"<>\"",
            &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21],
        ),
    ];
    let at = page.cell(block, 0, 4);
    for &(criterion, rows) in cases {
        let weighted: Vec<_> = rows.iter().map(|&row| 2_f64.powi(row as i32)).collect();
        let sum = weighted.iter().sum::<f64>();
        for name in [
            "COUNTIF",
            "COUNTIFS",
            "SUMIF",
            "SUMIFS",
            "AVERAGEIF",
            "AVERAGEIFS",
            "MAXIFS",
            "MINIFS",
        ] {
            let text = match name {
                "COUNTIF" | "COUNTIFS" => format!("={name}(A1:A22,{criterion})"),
                "SUMIF" | "AVERAGEIF" => format!("={name}(A1:A22,{criterion},B1:B22)"),
                _ => format!("={name}(B1:B22,A1:A22,{criterion})"),
            };
            let result = match page.ask(Asked::Evaluate {
                at: at.clone(),
                text: text.clone(),
                overrides: Vec::new(),
            }) {
                Ok(Answer::Evaluate(answer)) => answer.value,
                other => panic!("{text}: {other:?}"),
            };
            if name.starts_with("AVERAGE") && rows.is_empty() {
                assert_eq!(result.error_kind(), Some(ErrorKind::Div0), "{text}");
                continue;
            }
            let expected = if name.starts_with("COUNT") {
                rows.len() as f64
            } else if name.starts_with("AVERAGE") {
                sum / rows.len() as f64
            } else if name == "MAXIFS" {
                weighted.iter().copied().reduce(f64::max).unwrap_or(0.0)
            } else if name == "MINIFS" {
                weighted.iter().copied().reduce(f64::min).unwrap_or(0.0)
            } else {
                sum
            };
            assert!(
                matches!(result,Value::Literal(Literal::Number(n)) if n==expected),
                "{text}: {result:?}, expected {expected}"
            );
        }
    }
}

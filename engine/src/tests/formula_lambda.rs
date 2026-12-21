//! R180–R182: LET names, LAMBDA, function values and ISOMITTED,
//! through the byte API.
use super::formula_math::{evaluate, number};
use super::wire::Page;
use crate::*;

fn page() -> (Page, Address) {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let b = p.grid("Sheet", &[(0, 0, "1"), (1, 0, "-2"), (2, 0, "3"), (0, 1, "10")]);
    let at = p.cell(b, 0, 9);
    (p, at)
}

fn kind(value: &Value) -> Option<ErrorKind> {
    value.error_kind()
}

#[test]
fn r180_let_names_values_once_in_order_and_hide_outer_names() {
    let (mut p, at) = page();
    for (formula, expected) in [
        ("=LET(amount,7,amount+amount)", 14.0),
        ("=LET(amount,7,total,amount*3,total+amount)", 28.0),
        ("=LET(amount,7,AMOUNT+Amount)", 14.0),
        ("=LET(amount,7,LET(amount,20,amount)+amount)", 27.0),
        ("=LET(amount,7,LET(amount,amount+1,amount)+amount)", 15.0),
        ("=LET(_amount,7,_amount)", 7.0),
        ("=LET(amount,1/0,7)", 7.0),
        ("=LET(values,A1:A3,SUM(values)+SUM(values))", 4.0),
        ("=LET(amount,1,total,LET(amount,2,amount),amount+total)", 3.0),
    ] {
        number(&evaluate(&mut p, &at, formula), expected);
    }
    assert_eq!(
        kind(&evaluate(&mut p, &at, "=LET(amount,amount,amount)")),
        Some(ErrorKind::Name)
    );
    assert_eq!(
        kind(&evaluate(&mut p, &at, "=LET(amount,1/0,amount)")),
        Some(ErrorKind::Div0)
    );
}

#[test]
fn r181_lambdas_are_called_in_place_by_local_names_and_as_values() {
    let (mut p, at) = page();
    for (formula, expected) in [
        ("=LAMBDA(x,x*2)(5)", 10.0),
        ("=LAMBDA(7)()", 7.0),
        ("=lambda(Value,vAlUe+1)(5)", 6.0),
        ("=LET(addOne,LAMBDA(value,value+1),addOne(5))", 6.0),
        ("=LET(f,LAMBDA(value,value+1),f(f(3)))", 5.0),
        ("=LAMBDA(operation,operation(5))(LAMBDA(value,value+1))", 6.0),
        (
            "=LET(rate,0.2,calc,LAMBDA(amount,amount*rate),LET(rate,0.5,calc(100)))",
            20.0,
        ),
        (
            "=LET(make,LAMBDA(rate,LAMBDA(amount,amount*rate)),tax,make(0.2),tax(100))",
            20.0,
        ),
        ("=LET(x,2,LET(f,LAMBDA(y,x+y),LET(x,10,f(3))))", 5.0),
        (
            "=LAMBDA(amount,IF(TRUE,LAMBDA(other,amount+other),LAMBDA(other,0)))(2)(3)",
            5.0,
        ),
        ("=LET(f,IFERROR(LAMBDA(value,value+1),0),f(3))", 4.0),
        ("=LET(f,LAMBDA(self,n,IF(n=0,0,1+self(self,n-1))),f(f,5))", 5.0),
        ("=TYPE(LAMBDA(x,x))", 128.0),
        ("=LAMBDA(x,[y],IF(ISOMITTED(y),x,x*y))(3)", 3.0),
        ("=LAMBDA(x,[y],IF(ISOMITTED(y),x,x*y))(3,4)", 12.0),
        // A LET is a call too: what it gives is called, with the names
        // around the LAMBDA it gave (QA E10).
        ("=LET(x,5,LAMBDA(y,x+y))(1)", 6.0),
        ("=LET(f,LAMBDA(y,y+5),f)(1)", 6.0),
        ("=LET(x,2,LET(y,3,LAMBDA(z,x+y+z)))(4)", 9.0),
    ] {
        number(&evaluate(&mut p, &at, formula), expected);
    }
    for (formula, expected) in [
        ("=LAMBDA(x,x+1)", ErrorKind::Calc),
        ("=LAMBDA(a,b,a+b)(1)", ErrorKind::Value),
        ("=LAMBDA(x,x)(1,2)", ErrorKind::Value),
        ("=LET(f,3,f(2))", ErrorKind::Value),
        ("=LET(f,LAMBDA(n,IF(n=0,0,f(n-1))),f(3))", ErrorKind::Name),
        ("=LAMBDA(x,x)+1", ErrorKind::Value),
    ] {
        assert_eq!(kind(&evaluate(&mut p, &at, formula)), Some(expected), "{formula}");
    }
    assert!(matches!(
        evaluate(&mut p, &at, "=LAMBDA(a,b,ISOMITTED(b))(1,)"),
        Value::Literal(Literal::Boolean(true))
    ));
    assert!(matches!(
        evaluate(&mut p, &at, "=ISOMITTED(1)"),
        Value::Literal(Literal::Boolean(false))
    ));
}

/// A Name holding `formula`, through the byte API.
fn name(p: &mut Page, name: &str, formula: &str) -> Address {
    let made = p.apply(vec![Operation::AddName {
        name: name.into(),
        content: crate::names::Named::Value(Slot::new(Value::Empty)),
    }]);
    let Made::Name(id) = made.made[0] else {
        panic!("made {:?}", made.made)
    };
    let at = Address::name(id);
    p.apply(vec![Operation::SetFormula {
        at: at.clone(),
        text: formula.into(),
    }]);
    at
}

#[test]
fn r181_a_name_holding_a_lambda_is_called_by_name_and_may_call_itself() {
    let (mut p, at) = page();
    let tax = name(&mut p, "Tax", "=LAMBDA(amount,amount*0.2)");
    number(&evaluate(&mut p, &at, "=Tax(100)"), 20.0);
    let mapped = evaluate(&mut p, &at, "=MAP([100,200],Tax)");
    number(&crate::ops::item(&mapped, 1, 0), 40.0);
    // The Name's own result is the function nobody called (R182).
    assert_eq!(kind(&evaluate(&mut p, &at, "=Tax")), Some(ErrorKind::Calc));
    name(&mut p, "Fact", "=LAMBDA(n,IF(n<=1,1,n*Fact(n-1)))");
    number(&evaluate(&mut p, &at, "=Fact(5)"), 120.0);
    let _ = tax;
}

#[test]
fn r185_calls_too_deep_give_num_never_a_crash() {
    let (mut p, at) = page();
    number(
        &evaluate(&mut p, &at, "=LET(f,LAMBDA(self,n,IF(n=0,0,1+self(self,n-1))),f(f,50))"),
        50.0,
    );
    // R185: a plain self-call goes as deep as the
    // machine allows, not the host's stack.
    number(
        &evaluate(
            &mut p,
            &at,
            "=LET(f,LAMBDA(self,n,IF(n=0,0,1+self(self,n-1))),f(f,5000))",
        ),
        5000.0,
    );
    number(
        &evaluate(
            &mut p,
            &at,
            "=LET(f,LAMBDA(self,n,IF(n=0,0,1+SUM(1,IF(TRUE,MAX(0,self(self,n-1)),0)))),f(f,5000))",
        ),
        10000.0,
    );
    // Through MAP, REDUCE and the lazy arguments of built-ins
    // too, since nothing works a formula out on the host's stack.
    for formula in [
        "=LET(f,LAMBDA(self,n,IF(n=0,0,1+SUM(MAP(SEQUENCE(1),LAMBDA(v,self(self,n-1)))))),f(f,5000))",
        "=LET(f,LAMBDA(self,n,IF(n=0,0,1+REDUCE(0,SEQUENCE(1),LAMBDA(a,v,self(self,n-1))))),f(f,5000))",
        "=LET(f,LAMBDA(self,n,IFERROR(CHOOSE(IF(n=0,1,2),0,1+self(self,n-1)),-1)),f(f,5000))",
        "=LET(f,LAMBDA(self,n,IFS(n=0,0,TRUE,1+self(self,n-1))),f(f,5000))",
    ] {
        number(&evaluate(&mut p, &at, formula), 5000.0);
    }
    for formula in [
        "=LET(f,LAMBDA(self,n,IF(n=0,0,1+self(self,n-1))),f(f,200000))",
        "=LET(f,LAMBDA(self,n,IF(n=0,0,1+SUM(1,IF(TRUE,MAX(0,self(self,n-1)),0)))),f(f,200000))",
        "=LET(f,LAMBDA(self,n,IF(n=0,0,1+SUM(MAP(SEQUENCE(1),LAMBDA(v,self(self,n-1)))))),f(f,200000))",
    ] {
        let value = evaluate(&mut p, &at, formula);
        assert_eq!(kind(&value), Some(ErrorKind::Num), "{formula}");
        let Value::Error(error) = &value else { unreachable!() };
        assert_eq!(
            error.reason.as_ref().map(|reason| &*reason.code),
            Some("calls_too_deep")
        );
    }
    name(&mut p, "Down", "=LAMBDA(n,IF(n=0,0,1+Down(n-1)))");
    number(&evaluate(&mut p, &at, "=Down(5000)"), 5000.0);
    assert_eq!(kind(&evaluate(&mut p, &at, "=Down(200000)")), Some(ErrorKind::Num));
}

fn numbers(value: &Value) -> Vec<f64> {
    let (rows, columns) = match value {
        Value::List(list) => (list.len(), 1),
        Value::Array(array) => (array.rows(), array.columns()),
        other => panic!("not a container: {other:?}"),
    };
    let mut out = Vec::new();
    for row in 0..rows {
        for column in 0..columns {
            match crate::ops::item(value, row, column) {
                Value::Literal(Literal::Number(n)) => out.push(n),
                other => panic!("{row},{column}: {other:?}"),
            }
        }
    }
    out
}

#[test]
fn r183_reduce_scan_byrow_bycol_and_makearray() {
    let (mut p, at) = page();
    // A1:A3 is 1, -2, 3; B1 is 10.
    number(
        &evaluate(&mut p, &at, "=REDUCE(0,A1:A3,LAMBDA(total,value,total+value))"),
        2.0,
    );
    number(
        &evaluate(
            &mut p,
            &at,
            "=REDUCE(,A1:A3,LAMBDA(total,value,IF(ISOMITTED(total),value,total*value)))",
        ),
        -6.0,
    );
    number(&evaluate(&mut p, &at, "=REDUCE(1,[2,3],LAMBDA(a,b,a*b))"), 6.0);
    let scan = evaluate(&mut p, &at, "=SCAN(0,A1:A3,LAMBDA(total,value,total+value))");
    assert!(matches!(scan, Value::Array(_)));
    assert_eq!(numbers(&scan), [1.0, -1.0, 2.0]);
    let scan = evaluate(&mut p, &at, "=SCAN(0,[1,2,3],LAMBDA(a,b,a+b))");
    assert!(matches!(scan, Value::List(_)));
    assert_eq!(numbers(&scan), [1.0, 3.0, 6.0]);
    assert_eq!(
        numbers(&evaluate(&mut p, &at, "=BYROW({1,2;3,4},LAMBDA(row,SUM(row)))")),
        [3.0, 7.0]
    );
    assert_eq!(
        numbers(&evaluate(&mut p, &at, "=BYCOL({1,2;3,4},LAMBDA(column,SUM(column)))")),
        [4.0, 6.0]
    );
    assert_eq!(numbers(&evaluate(&mut p, &at, "=BYROW({1,2;3,4},SUM)")), [3.0, 7.0]);
    assert_eq!(numbers(&evaluate(&mut p, &at, "=BYCOL({1,2;3,4},MAX)")), [3.0, 4.0]);
    assert_eq!(
        numbers(&evaluate(&mut p, &at, "=BYROW([1,2],LAMBDA(item,item*10))")),
        [10.0, 20.0]
    );
    assert_eq!(numbers(&evaluate(&mut p, &at, "=BYCOL([1,2],SUM)")), [3.0]);
    let made = evaluate(&mut p, &at, "=MAKEARRAY(2,3,LAMBDA(row,column,row*10+column))");
    assert_eq!(numbers(&made), [11.0, 12.0, 13.0, 21.0, 22.0, 23.0]);
    assert_eq!(
        numbers(&evaluate(&mut p, &at, "=MAP({1,2;3,4},{10,20;30,40},LAMBDA(a,b,a+b))")),
        [11.0, 22.0, 33.0, 44.0]
    );
    for (formula, expected, code) in [
        ("=MAP({1,2},{1,2,3},LAMBDA(a,b,a+b))", ErrorKind::Value, "sizes_differ"),
        ("=MAP({1,2},3)", ErrorKind::Value, "not_a_function"),
        ("=MAP({1,2},LAMBDA(a,b,a))", ErrorKind::Value, "wrong_argument_count"),
        ("=MAP({1,2},LAMBDA(a,{1,2}))", ErrorKind::Calc, "one_value_per_position"),
        ("=MAKEARRAY(0,2,LAMBDA(r,c,1))", ErrorKind::Value, "count_below_one"),
        ("=MAKEARRAY(\"2\",2,LAMBDA(r,c,1))", ErrorKind::Value, "expected_number"),
        (
            "=MAKEARRAY(100000,100000,LAMBDA(r,c,1))",
            ErrorKind::Num,
            "too_many_elements",
        ),
        ("=REDUCE(0,{1,2},LAMBDA(a,a))", ErrorKind::Value, "wrong_argument_count"),
        (
            "=BYROW({1,2},LAMBDA(row,row))",
            ErrorKind::Calc,
            "one_value_per_position",
        ),
    ] {
        let value = evaluate(&mut p, &at, formula);
        let found = match &value {
            Value::Error(error) => Some((error.kind, error.reason.as_ref().map(|reason| reason.code.to_string()))),
            Value::List(_) | Value::Array(_) => match crate::ops::item(&value, 0, 0) {
                Value::Error(error) => Some((error.kind, error.reason.as_ref().map(|reason| reason.code.to_string()))),
                _ => None,
            },
            _ => None,
        };
        assert_eq!(found, Some((expected, Some(code.to_string()))), "{formula}: {value:?}");
    }
    // An input that is an error passes through (R89).
    assert_eq!(
        kind(&evaluate(&mut p, &at, "=MAP(1/0,LAMBDA(a,a))")),
        Some(ErrorKind::Div0)
    );
    assert_eq!(
        kind(&evaluate(&mut p, &at, "=REDUCE(0,1/0,LAMBDA(a,b,a))")),
        Some(ErrorKind::Div0)
    );
}

#[test]
fn r181_local_names_and_named_lambdas_follow_edits_and_undo() {
    let mut p = Page::with_functions(crate::shapes::shaped());
    let sheet = p.grid("Sheet", &[(0, 0, "1"), (0, 1, "10")]);
    let at = p.cell(sheet, 0, 9);
    let set = |p: &mut Page, row: u32, column: u32, text: &str| {
        let at = p.cell(sheet, row, column);
        p.apply(vec![Operation::SetFormula { at, text: text.into() }])
    };
    // A caller written before its Name exists binds once the Name is made.
    set(&mut p, 0, 3, "=Double(B1)");
    assert_eq!(kind(&evaluate(&mut p, &at, "=D1")), Some(ErrorKind::Name));
    let double = name(&mut p, "Double", "=LAMBDA(n,n*2)");
    number(&evaluate(&mut p, &at, "=D1"), 20.0);
    // A local name follows the cell it reads.
    set(&mut p, 1, 3, "=LET(base,B1,f,LAMBDA(n,n+base),f(1))");
    number(&evaluate(&mut p, &at, "=D2"), 11.0);
    let edit = p.apply(vec![Operation::SetValue {
        at: p.cell(sheet, 0, 1),
        value: Value::number(5.0),
    }]);
    number(&evaluate(&mut p, &at, "=D1"), 10.0);
    number(&evaluate(&mut p, &at, "=D2"), 6.0);
    assert!(matches!(p.send(Request::Undo(edit.record.clone())), Reply::Undo(Ok(_))));
    number(&evaluate(&mut p, &at, "=D1"), 20.0);
    number(&evaluate(&mut p, &at, "=D2"), 11.0);
    // Changing the Name's LAMBDA works out its callers again, and undo puts
    // the old one back from its sealed record.
    let change = p.apply(vec![Operation::SetFormula {
        at: double.clone(),
        text: "=LAMBDA(n,n*3)".into(),
    }]);
    number(&evaluate(&mut p, &at, "=D1"), 30.0);
    assert!(matches!(
        p.send(Request::Undo(change.record.clone())),
        Reply::Undo(Ok(_))
    ));
    number(&evaluate(&mut p, &at, "=D1"), 20.0);
    assert!(matches!(p.send(Request::Redo(change.record)), Reply::Redo(Ok(_))));
    number(&evaluate(&mut p, &at, "=D1"), 30.0);
    // A Name's LAMBDA that reads a cell: its callers follow that cell.
    name(&mut p, "Plus", "=LAMBDA(n,n+Sheet!A1)");
    set(&mut p, 2, 3, "=Plus(100)");
    number(&evaluate(&mut p, &at, "=D3"), 101.0);
    p.apply(vec![Operation::SetValue {
        at: p.cell(sheet, 0, 0),
        value: Value::number(50.0),
    }]);
    number(&evaluate(&mut p, &at, "=D3"), 150.0);
    // A formula overwritten and undone comes back whole from its seal.
    let over = p.apply(vec![Operation::SetValue {
        at: p.cell(sheet, 1, 3),
        value: Value::number(7.0),
    }]);
    number(&evaluate(&mut p, &at, "=D2"), 7.0);
    assert!(matches!(p.send(Request::Undo(over.record)), Reply::Undo(Ok(_))));
    number(&evaluate(&mut p, &at, "=D2"), 11.0);
}

#[test]
fn r180_r181_formula_text_reads_back_as_written() {
    let mut f = super::formulas::fixture();
    f.functions = crate::shapes::shaped();
    for text in [
        "=LET(amount, 7, total, amount*3, total+amount)",
        "=LAMBDA(x, [y], IF(ISOMITTED(y), x, x*y))(3)",
        "=LET(f, LAMBDA(value, value+1), f(f(3)))",
        "=BYROW(Sales, SUM)",
        "=MAP(Series, LAMBDA(item, item*2))",
        "=LET(sum, 7, sum+SUM(1, 2))",
        "=LET(x, 5, LAMBDA(y, x+y))(1)",
    ] {
        assert_eq!(f.round(text), text);
    }
}

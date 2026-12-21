//! R55–R57, R41, R87, R90: the formula compiler. Text into a tree with numeric
//! references, and the tree back into tidy text.

use super::PushRow;
use crate::document::DATA;
use crate::limits::MAX_FORMULA_CHARS;
use crate::*;

fn number(n: f64) -> Slot {
    Slot::new(Value::number(n))
}

fn text(t: &str) -> Slot {
    Slot::new(Value::text(t))
}

/// One document with something of every kind to refer to:
/// - `Revenue` and `Sales by region`: Grids;
/// - `Chart1`: a `chart_type` property;
/// - `Series`: a List of five numbers;
/// - `Sales`: a 3 × 3 Array;
/// - `Orders`: a Table with `Name` and `Unit price`, three rows;
/// - `Notes`: a block with no data, for formulas in properties;
/// - the named item `Rate`.
///
/// The function table has `TESTFN` (any number of arguments) and `TWOARGS`
/// (exactly two). They are made up: no real function is added (R59).
pub(crate) struct Fixture {
    pub(crate) doc: Document,
    pub(crate) functions: Functions,
    pub(crate) revenue: BlockId,
    pub(crate) chart: BlockId,
    pub(crate) orders: BlockId,
    pub(crate) notes: BlockId,
    pub(crate) rate: NameId,
}

pub(crate) fn block(doc: &mut Document, name: &str, data: Option<Value>) -> BlockId {
    let id = doc.add_block();
    doc.set_block_name(id, name).unwrap();
    if let Some(data) = data {
        doc.set_property(id, DATA, Slot::new(data)).unwrap();
    }
    id
}

pub(crate) fn functions() -> Functions {
    let mut functions = Functions::new();
    functions.register("TESTFN", 0, None).unwrap();
    functions.register("TWOARGS", 2, Some(2)).unwrap();
    functions
}

pub(crate) fn fixture() -> Fixture {
    let mut doc = Document::new();
    let mut grid = Grid::new();
    grid.set(2, 1, number(10.0)).unwrap();
    let revenue = block(&mut doc, "Revenue", Some(grid.into()));
    block(&mut doc, "Sales by region", Some(Grid::new().into()));
    let chart = block(&mut doc, "Chart1", None);
    doc.set_property(chart, "chart_type", text("bar")).unwrap();
    let series = List::from_slots((1..=5).map(|n| number(f64::from(n)))).unwrap();
    block(&mut doc, "Series", Some(series.into()));
    let rows = (0..3)
        .map(|r| (0..3).map(|c| number(f64::from(r * 3 + c))).collect())
        .collect();
    block(&mut doc, "Sales", Some(Array::from_rows(rows).unwrap().into()));
    let mut table = Table::new(&["Name", "Unit price"]).unwrap();
    for (name, price) in [("Pen", 2.0), ("Ink", 5.0), ("Pad", 3.0)] {
        table.push_row(vec![text(name), number(price)]).unwrap();
    }
    let orders = block(&mut doc, "Orders", Some(table.into()));
    let notes = block(&mut doc, "Notes", None);
    let rate = doc.add_named_item("Rate", number(0.2)).unwrap();
    Fixture {
        doc,
        functions: functions(),
        revenue,
        chart,
        orders,
        notes,
        rate,
    }
}

impl Fixture {
    /// The address of a Grid cell of a block, row and column from 0.
    pub(crate) fn cell(&mut self, block: BlockId, row: u32, column: u32) -> Address {
        let data = self.doc.keys.intern(DATA);
        Address::block(block)
            .then(Step::Key(data))
            .then(Step::Cell(row, column))
    }

    /// The address of a property of a block.
    pub(crate) fn property(&mut self, block: BlockId, key: &str) -> Address {
        Address::block(block).then(Step::Key(self.doc.keys.intern(key)))
    }

    pub(crate) fn compile(&mut self, text: &str, at: &Address) -> Result<Formula, EngineError> {
        self.doc.compile(text, at, &self.functions)
    }

    pub(crate) fn text(&self, formula: &Formula, at: &Address) -> String {
        self.doc.formula_text(formula, at, &self.functions).unwrap()
    }

    /// Text, then tree, then text, at a property of `Notes`.
    pub(crate) fn round(&mut self, text: &str) -> String {
        let at = self.property(self.notes, "x");
        self.round_at(text, &at)
    }

    pub(crate) fn round_at(&mut self, text: &str, at: &Address) -> String {
        let formula = self.compile(text, at).unwrap_or_else(|e| panic!("{text}: {e:?}"));
        self.text(&formula, at)
    }

    /// The one reference a formula is.
    pub(crate) fn reference(&mut self, text: &str, at: &Address) -> FormulaRef {
        match self.compile(text, at).unwrap().tree() {
            Node::Reference(reference) => reference.clone(),
            other => panic!("not a reference: {other:?}"),
        }
    }
}

fn data_key(f: &Fixture) -> KeyId {
    f.doc.keys().id(DATA).unwrap()
}

// --- Grammar (R55) ----------------------------------------------------------

#[test]
fn r55_text_is_rebuilt_tidily() {
    let mut f = fixture();
    for (typed, tidy) in [
        ("= 1 + 2 * 3", "=1+2*3"),
        ("=TESTFN( 1 ,2,  3 )", "=TESTFN(1, 2, 3)"),
        ("=testfn(1)", "=TESTFN(1)"),
        ("=\t-2 ^ 2", "=-2^2"),
        ("=1 <> 2", "=1<>2"),
        ("=\"a\" & \"b\"", "=\"a\"&\"b\""),
        ("=( 1 + 2 ) * 3", "=(1+2)*3"),
        ("=((A1))", "=((A1))"),
        ("=true", "=TRUE"),
        ("=False", "=FALSE"),
        ("=#n/a", "=#N/A"),
        ("={1, 2; 3, 4}", "={1,2;3,4}"),
        ("=5 %", "=5%"),
    ] {
        assert_eq!(f.round(typed), tidy, "{typed}");
    }
}

#[test]
fn r55_operators_follow_excels_precedence() {
    let mut f = fixture();
    let at = f.property(f.notes, "x");
    let tree = |f: &mut Fixture, text: &str| f.compile(text, &at).unwrap().tree().clone();
    let shape = |node: &Node| -> String {
        fn walk(node: &Node) -> String {
            match node {
                Node::Number(n) => n.to_string(),
                Node::Prefix(Prefix::Minus, inner) => format!("(neg {})", walk(inner)),
                Node::Prefix(Prefix::Plus, inner) => format!("(pos {})", walk(inner)),
                Node::Percent(inner) => format!("(pct {})", walk(inner)),
                // A chain reads left to right, as nested pairs.
                Node::Chain(first, rest) => rest.iter().fold(walk(first), |left, (op, right)| {
                    format!("({} {} {})", op.symbol(), left, walk(right))
                }),
                Node::Text(t) => format!("{t:?}"),
                other => format!("{other:?}"),
            }
        }
        walk(node)
    };
    for (text, expected) in [
        ("=1+2*3", "(+ 1 (* 2 3))"),
        ("=1*2+3", "(+ (* 1 2) 3)"),
        // Unary minus binds tighter than ^, as in Excel.
        ("=-2^2", "(^ (neg 2) 2)"),
        ("=2^-2", "(^ 2 (neg 2))"),
        // ^ is left-associative.
        ("=2^3^2", "(^ (^ 2 3) 2)"),
        // % binds tighter than ^ and looser than the sign.
        ("=2^3%", "(^ 2 (pct 3))"),
        ("=-3%", "(pct (neg 3))"),
        ("=2*3%", "(* 2 (pct 3))"),
        ("=1-2-3", "(- (- 1 2) 3)"),
        ("=1+2&3", "(& (+ 1 2) 3)"),
        ("=1&2=3", "(= (& 1 2) 3)"),
        ("=1<2=TRUE", "(= (< 1 2) Boolean(true))"),
        ("=--1", "(neg (neg 1))"),
        ("=+1", "(pos 1)"),
    ] {
        assert_eq!(shape(&tree(&mut f, text)), expected, "{text}");
    }
}

#[test]
fn r55_literals() {
    let mut f = fixture();
    for text in [
        "=1",
        "=0.5",
        "=\"say \"\"hi\"\"\"",
        "=\"\"",
        "=TRUE",
        "={1,2;3,4}",
        "={-1,\"a\";TRUE,#N/A}",
        "={1}",
    ] {
        assert_eq!(f.round(text), text);
    }
    for kind in ErrorKind::ALL {
        let text = format!("={}", kind.model_name());
        assert_eq!(f.round(&text), text);
    }
    assert_eq!(f.round("=.5"), "=0.5");
    assert_eq!(f.round("=1."), "=1");
    assert_eq!(f.round("=1e3"), "=1000");
    assert_eq!(f.round("=2.50"), "=2.5");
}

#[test]
fn r55_array_literals_hold_constants_only() {
    // Numbers with an optional minus, text, TRUE, FALSE and errors.
    let mut f = fixture();
    let at = f.property(f.notes, "x");
    for text in [
        "={A1}",
        "={1+1}",
        "={TESTFN()}",
        "={+1}",
        "={1,,2}",
        "={1,2;3}",
        "={}",
        "={1;}",
    ] {
        assert_eq!(
            f.compile(text, &at).map(|_| ()),
            Err(EngineError::InvalidFormula),
            "{text}"
        );
    }
}

#[test]
fn r55_text_that_doesnt_parse_answers_invalid_formula() {
    // The text starts with `=`; stray or missing tokens, unclosed
    // quotes or brackets and wrong argument counts answer invalid_formula.
    let mut f = fixture();
    let at = f.property(f.notes, "x");
    for text in [
        "1+1",
        "",
        "=",
        "=1+",
        "=(1",
        "=1)",
        "=\"open",
        "=1 2",
        "=TWOARGS(1)",
        "=TWOARGS(1,2,3)",
        "=TESTFN(1",
        "=*1",
        "=#WHAT!",
        "=1,2",
    ] {
        assert_eq!(
            f.compile(text, &at).map(|_| ()),
            Err(EngineError::InvalidFormula),
            "{text:?}"
        );
    }
}

#[test]
fn r55_space_intersection_isnt_supported() {
    let mut f = fixture();
    let at = f.cell(f.revenue, 0, 5);
    assert_eq!(
        f.compile("=A1:B2 B1:C3", &at).map(|_| ()),
        Err(EngineError::InvalidFormula)
    );
}

#[test]
fn r90_a_formula_over_8192_characters_answers_out_of_range() {
    // Like every other limit in R90.
    let mut f = fixture();
    let at = f.property(f.notes, "x");
    let fits = format!("=\"{}\"", "a".repeat(8_189));
    assert_eq!(fits.chars().count(), 8_192);
    assert!(f.compile(&fits, &at).is_ok());
    let over = format!("=\"{}\"", "a".repeat(8_190));
    assert_eq!(f.compile(&over, &at).map(|_| ()), Err(EngineError::OutOfRange));
    // Characters, not bytes, are counted.
    let wide = format!("=\"{}\"", "é".repeat(8_189));
    assert_eq!(wide.chars().count(), 8_192);
    assert!(f.compile(&wide, &at).is_ok());
}

#[test]
fn r55_numbers_are_written_as_the_shortest_round_trip() {
    // Plain digits from 1e-7 up to 1e21, the `1E+21` form outside.
    for (number, text) in [
        (0.0, "0"),
        (123.0, "123"),
        (0.1, "0.1"),
        (1e-7, "0.0000001"),
        (1.5e-8, "1.5E-8"),
        (1e20, "100000000000000000000"),
        (1e21, "1E+21"),
        (1.25e300, "1.25E+300"),
        (-2.5, "-2.5"),
        (0.30000000000000004, "0.30000000000000004"),
    ] {
        assert_eq!(number_text(number), text);
        assert_eq!(number_text(number).parse::<f64>().unwrap(), number);
    }
    let mut f = fixture();
    assert_eq!(f.round("=1E+21"), "=1E+21");
    assert_eq!(f.round("=1e21"), "=1E+21");
    assert_eq!(f.round("={-1.5E-8}"), "={-1.5E-8}");
}

#[test]
fn r55_a_number_too_large_to_hold_answers_invalid_formula() {
    // Gate 5 (was ): as Excel does.
    let mut f = fixture();
    let at = f.property(f.notes, "x");
    for text in ["=1e999", "=-1E+400", "={1e999}"] {
        assert_eq!(
            f.compile(text, &at).map(|_| ()),
            Err(EngineError::InvalidFormula),
            "{text}"
        );
    }
}

// --- Functions (R55, R59) ---------------------------------------------------

#[test]
fn r55_functions_come_from_the_table_the_compiler_is_given() {
    let mut f = fixture();
    let at = f.property(f.notes, "x");
    let id = f.functions.id("testfn").unwrap();
    let formula = f.compile("=TestFn(1, 2)", &at).unwrap();
    assert!(matches!(formula.tree(), Node::Call(called, arguments) if *called == id && arguments.len() == 2));
    // The compiler owns no functions: with an empty table, every call is
    // unknown.
    let empty = Functions::new();
    let unknown = f.doc.compile("=TESTFN(1)", &at, &empty).unwrap();
    assert!(matches!(unknown.tree(), Node::UnknownCall(..)));
    // A name that isn't a function name can't be registered.
    let mut table = Functions::new();
    assert_eq!(table.register("1X", 0, None), Err(EngineError::InvalidName));
    assert_eq!(table.register("A B", 0, None), Err(EngineError::InvalidName));
    table.register("TEST.FN", 1, Some(1)).unwrap();
    assert_eq!(table.register("test.fn", 0, None), Err(EngineError::NameTaken));
    // Gate 5: a tree printed with a table missing its id writes `#REF!` in
    // the call's place, as a broken reference does.
    assert_eq!(f.doc.formula_text(&formula, &at, &empty).unwrap(), "=#REF!");
}

#[test]
fn r55_a_function_name_not_in_the_table_is_an_unknown_function() {
    let mut f = fixture();
    let at = f.property(f.notes, "x");
    let formula = f.compile("=NOSUCH(1, A1)", &at).unwrap();
    assert!(
        matches!(formula.tree(), Node::UnknownCall(name, arguments) if &**name == "NOSUCH" && arguments.len() == 2)
    );
    assert_eq!(f.text(&formula, &at), "=NOSUCH(1, A1)");
    // R181: a word that could be a Name is called as one: a Name holding a
    // LAMBDA made later binds it. Until then it reads `#NAME?`.
    let formula = f.compile("=nosuch(1, A1)", &at).unwrap();
    assert!(
        matches!(formula.tree(), Node::Invoke(callee, arguments) if arguments.len() == 2 && matches!(**callee, Node::Reference(_)))
    );
    assert_eq!(f.text(&formula, &at), "=nosuch(1, A1)");
    // A name with a dot reads as a function name before `(`.
    assert_eq!(f.round("=STDEV.S(1)"), "=STDEV.S(1)");
}

#[test]
fn r55_arguments_can_be_left_empty() {
    // Written back as typed.
    let mut f = fixture();
    assert_eq!(f.round("=TESTFN(1,,2)"), "=TESTFN(1, , 2)");
    assert_eq!(f.round("=TESTFN(,)"), "=TESTFN(, )");
    assert_eq!(f.round("=TESTFN()"), "=TESTFN()");
    assert_eq!(f.round("=TWOARGS(,)"), "=TWOARGS(, )");
    let at = f.property(f.notes, "x");
    let formula = f.compile("=TESTFN()", &at).unwrap();
    assert!(matches!(formula.tree(), Node::Call(_, arguments) if arguments.is_empty()));
}

// --- References (R41, R55) --------------------------------------------------

#[test]
fn r55_references_read_every_r41_form() {
    let mut f = fixture();
    for text in [
        "=Revenue!B3",
        "='Sales by region'!B3",
        "=Chart1.chart_type",
        "=Orders[Name][3]",
        "=Orders[Unit price][2]",
        "=Sales[1][2]",
        "=Series[2]",
        "=Rate",
        "=Revenue!B3+Series[1]*Rate",
    ] {
        assert_eq!(f.round(text), text);
    }
    // The long form and needless quotes are read, and written the short way.
    assert_eq!(f.round("=Revenue.data!B3"), "=Revenue!B3");
    assert_eq!(f.round("=Sales.data[1][2]"), "=Sales[1][2]");
    assert_eq!(f.round("='Revenue'!B3"), "=Revenue!B3");
    // Stored by id and position (R40, R55).
    let at = f.property(f.notes, "x");
    let reference = f.reference("=Revenue!B3", &at);
    assert_eq!(reference.target, Target::Block(f.revenue));
    let data = data_key(&f);
    assert_eq!(
        reference.path,
        [
            RefStep::Key(data),
            RefStep::Cell(CellRef {
                row: Coord::Relative(2),
                column: Coord::Relative(1)
            })
        ]
    );
    let orders = f.reference("=Orders[Name][3]", &at);
    let Value::Table(table) = f.doc.block(f.orders).unwrap().get(DATA).unwrap().value().unwrap() else {
        panic!()
    };
    let name = table.field_id("Name").unwrap();
    assert_eq!(orders.path, [RefStep::Key(data), RefStep::Field(name, 2)]);
    assert_eq!(f.reference("=Rate", &at).target, Target::Name(f.rate));
}

#[test]
fn r55_a_plain_cell_is_a_cell_of_the_formulas_own_grid() {
    let mut f = fixture();
    let at = f.cell(f.revenue, 0, 0);
    let reference = f.reference("=B3", &at);
    assert_eq!(reference.target, Target::Own);
    assert_eq!(f.round_at("=b3+B3", &at), "=b3+B3");
    // Steps go on inside the cell's value (R41). A blank cell holds nothing
    // yet, so the key is stored as it is; a number has no keys.
    assert_eq!(f.round_at("=D9.note", &at), "=D9.note");
    assert_eq!(
        f.compile("=B3.note", &at).map(|_| ()),
        Err(EngineError::InvalidReference)
    );
}

#[test]
fn r55_a_plain_cell_in_a_named_items_formula_answers_invalid_reference() {
    // A named item has no Grid of its own.
    let mut f = fixture();
    let at = Address::name(f.rate);
    assert_eq!(f.compile("=B3", &at).map(|_| ()), Err(EngineError::InvalidReference));
    assert_eq!(f.round_at("=Revenue!B3", &at), "=Revenue!B3");
}

#[test]
fn r55_relative_parts_are_offsets_from_the_formulas_slot() {
    let mut f = fixture();
    let b2 = f.cell(f.revenue, 1, 1);
    for (text, row, column) in [
        ("=A1", Coord::Relative(-1), Coord::Relative(-1)),
        ("=$A$1", Coord::Absolute(0), Coord::Absolute(0)),
        ("=A$1", Coord::Absolute(0), Coord::Relative(-1)),
        ("=$A1", Coord::Relative(-1), Coord::Absolute(0)),
    ] {
        let reference = f.reference(text, &b2);
        assert_eq!(reference.path, [RefStep::Cell(CellRef { row, column })], "{text}");
        assert_eq!(f.round_at(text, &b2), text);
    }
    // The same tree, shown at C4, points one row and column further on.
    let formula = f.compile("=A1+$A$1", &b2).unwrap();
    let c4 = f.cell(f.revenue, 3, 2);
    assert_eq!(f.text(&formula, &c4), "=B3+$A$1");
    // An offset that lands off the grid is a broken reference.
    let a1 = f.cell(f.revenue, 0, 0);
    assert_eq!(f.text(&formula, &a1), "=#REF!+$A$1");
}

#[test]
fn r55_outside_a_grid_cell_offsets_are_measured_from_a1() {
    // So relative references act as fixed positions written without `$`.
    let mut f = fixture();
    let at = f.property(f.notes, "x");
    let reference = f.reference("=Revenue!B3", &at);
    let RefStep::Cell(cell) = reference.path[1].clone() else {
        panic!()
    };
    assert_eq!(cell.row, Coord::Relative(2));
    assert_eq!(cell.column, Coord::Relative(1));
    let other = f.property(f.chart, "y");
    let formula = f.compile("=Revenue!B3", &at).unwrap();
    assert_eq!(f.text(&formula, &other), "=Revenue!B3");
}

#[test]
fn r55_table_list_array_and_property_references_are_absolute() {
    let mut f = fixture();
    let a1 = f.cell(f.revenue, 0, 0);
    let c9 = f.cell(f.revenue, 8, 2);
    for text in [
        "=Series[2]",
        "=Sales[1][2]",
        "=Orders[Name][3]",
        "=Chart1.chart_type",
        "=Rate",
    ] {
        let first = f.compile(text, &a1).unwrap();
        let second = f.compile(text, &c9).unwrap();
        assert!(first.same_tree(&second), "{text}");
        assert_eq!(f.text(&first, &c9), text);
    }
}

#[test]
fn r55_a_reference_that_cant_be_stored_is_refused_with_r41s_kind() {
    let mut f = fixture();
    let at = f.property(f.notes, "x");
    for (text, error) in [
        ("=Orders[Nope][1]", EngineError::MissingField),
        ("=Chart1.chart_type[1]", EngineError::InvalidReference),
        ("=Revenue[1]", EngineError::InvalidReference),
        ("=Series!B3", EngineError::InvalidReference),
        ("=Chart1.chart_type.x", EngineError::InvalidReference),
        ("=Sales[1]", EngineError::InvalidReference),
        ("=Series[0]", EngineError::OutOfRange),
        ("=ZZZZ1", EngineError::OutOfRange),
        ("=A1048577", EngineError::OutOfRange),
        ("=Rev_enue!B3", EngineError::InvalidReference),
    ] {
        let at = if text.starts_with("=Z") || text.starts_with("=A") {
            f.cell(f.revenue, 0, 0)
        } else {
            at.clone()
        };
        assert_eq!(f.compile(text, &at).map(|_| ()), Err(error), "{text}");
    }
    // A key or a position that just isn't there yet is stored as it is.
    assert_eq!(f.round("=Chart1.missing"), "=Chart1.missing");
    assert_eq!(f.round("=Series[99]"), "=Series[99]");
    assert_eq!(f.round("=Orders[Name][99]"), "=Orders[Name][99]");
}

#[test]
fn r87_names_are_looked_up_without_case() {
    let mut f = fixture();
    assert_eq!(f.round("=revenue!B3"), "=Revenue!B3");
    assert_eq!(f.round("='SALES BY REGION'!B3"), "='Sales by region'!B3");
    assert_eq!(f.round("=orders[name][1]"), "=Orders[Name][1]");
    assert_eq!(f.round("=chart1.CHART_TYPE"), "=Chart1.chart_type");
    // All capitals is a cell, never a name (R13): CHART1 is past the columns.
    assert_eq!(
        {
            let a1 = f.cell(f.revenue, 0, 0);
            f.compile("=CHART1", &a1).map(|_| ())
        },
        Err(EngineError::OutOfRange)
    );
    assert_eq!(f.round("=rate"), "=Rate");
}

#[test]
fn r41_a_rename_shows_in_the_rebuilt_text() {
    let mut f = fixture();
    let at = f.property(f.notes, "x");
    let formula = f
        .compile("=Revenue!B3+Orders[Name][1]+Rate+Chart1.chart_type", &at)
        .unwrap();
    f.doc.set_block_name(f.revenue, "Income").unwrap();
    f.doc.set_block_name(f.orders, "Order book").unwrap();
    f.doc.rename_named_item(f.rate, "Tax").unwrap();
    assert_eq!(
        f.text(&formula, &at),
        "=Income!B3+'Order book'[Name][1]+Tax+Chart1.chart_type"
    );
}

#[test]
fn r55_text_tree_text_is_stable() {
    let mut f = fixture();
    let at = f.cell(f.revenue, 4, 4);
    for typed in [
        "= ( Revenue!B3 + $A$1 ) * -2 ^ 2 %",
        "=TESTFN( A1:B2 , Series[2:3] , {1,2;3,4} , \"x\"\"y\" )",
        "=Orders['Unit price'][1:2]&Chart1.chart_type",
        "=Missing.thing!C3",
        "=nosuch(,TRUE,)",
        "=B:B>3:3",
    ] {
        let once = f.round_at(typed, &at);
        let twice = f.round_at(&once, &at);
        assert_eq!(once, twice, "{typed}");
        let first = f.compile(&once, &at).unwrap();
        let second = f.compile(&twice, &at).unwrap();
        assert!(first.same_tree(&second), "{typed}");
    }
}

#[test]
fn compiling_a_step_into_a_formulas_result_is_unspecified() {
    let mut f = fixture();
    let at = f.property(f.notes, "x");
    let formula = f.compile("=1+1", &at).unwrap();
    f.doc.set_property(f.notes, "x", Slot::from(formula)).unwrap();
    // The compiler doesn't read results; stepping into one is open.
    assert_eq!(
        f.compile("=Notes.x[1]", &at).map(|_| ()).unwrap_err().kind(),
        EngineErrorKind::Unspecified
    );
    // Nor does reaching an address through it.
    assert_eq!(
        f.doc.reach(&at.clone().then(Step::Item(0))).map(|_| ()),
        Err(EngineError::Unspecified(Question::IntoFormulaResult))
    );
}

#[test]
fn r33_a_formula_slot_stores_no_result() {
    let mut f = fixture();
    let at = f.property(f.notes, "x");
    let formula = f.compile("=1+1", &at).unwrap();
    let slot = Slot::from(formula);
    assert!(slot.value().is_none());
    assert!(slot.compiled().is_some());
}

// --- Gate 5 -------------------------------------------------------------------

/// `n` opens of `open`, a `1`, then `n` of `close`.
fn nested(open: &str, close: &str, n: usize) -> String {
    format!("={}1{}", open.repeat(n), close.repeat(n))
}

#[test]
fn r90_formula_nesting_stops_at_64_levels() {
    let mut f = fixture();
    let at = f.property(f.notes, "x");
    // Each group, call, array literal and unary sign is a level. Past 64,
    // and at 8,000 or as many as fit in 8,192 characters, it answers
    // too_deep without running out of stack.
    let kinds: [(&str, &str); 6] = [
        ("(", ")"),
        ("TESTFN(", ")"),
        ("F(", ")"),
        ("-", ""),
        ("+", ""),
        ("", "%"),
    ];
    for (open, close) in kinds {
        let at_limit = nested(open, close, 64);
        let formula = f.compile(&at_limit, &at).unwrap_or_else(|e| panic!("{open}: {e:?}"));
        assert_eq!(f.text(&formula, &at), at_limit, "{open}{close}");
        let fits = (MAX_FORMULA_CHARS - 2) / (open.len() + close.len());
        for n in [65, fits.min(8_000)] {
            assert_eq!(
                f.compile(&nested(open, close, n), &at).map(|_| ()),
                Err(EngineError::TooDeep),
                "{open}{close} x{n}"
            );
        }
    }
    // An array literal is a level too: 63 groups and an array fit, 64 don't.
    let groups = |n: usize| format!("={}{{1}}{}", "(".repeat(n), ")".repeat(n));
    assert!(f.compile(&groups(63), &at).is_ok());
    assert_eq!(f.compile(&groups(64), &at).map(|_| ()), Err(EngineError::TooDeep));
    // Kinds mix: 32 groups around 33 minus signs is 65 levels.
    let mixed = format!("={}{}1{}", "(".repeat(32), "-".repeat(33), ")".repeat(32));
    assert_eq!(f.compile(&mixed, &at).map(|_| ()), Err(EngineError::TooDeep));
    let mixed = format!("={}{}1{}", "(".repeat(32), "-".repeat(32), ")".repeat(32));
    assert!(f.compile(&mixed, &at).is_ok());
    // `%` after a deep operand counts the operand's levels.
    assert_eq!(
        f.compile(&format!("={}1{}%", "(".repeat(64), ")".repeat(64)), &at)
            .map(|_| ()),
        Err(EngineError::TooDeep)
    );
}

#[test]
fn r90_a_long_chain_of_operators_is_not_nesting() {
    // Gate 5: a flat chain of binary operators reads, stores and prints back
    // without running out of stack, up to the 8,192-character cap.
    let mut f = fixture();
    let at = f.property(f.notes, "x");
    let chain = format!("=1{}", "+1".repeat(4_000));
    let formula = f.compile(&chain, &at).unwrap();
    assert_eq!(f.text(&formula, &at), chain);
    let again = f.compile(&chain, &at).unwrap();
    assert!(formula.same_tree(&again));
}

#[test]
fn r13_a_quoted_name_r13_forbids_answers_invalid_reference() {
    // Gate 5: no block could ever take these names, and their text would
    // change meaning on the way back.
    let mut f = fixture();
    let at = f.property(f.notes, "x");
    for text in [
        "='A1'",
        "='TRUE'",
        "='true'",
        "='123'",
        "='A1'!B3",
        "='NEW BLOCK'",
        "=' x'",
    ] {
        assert_eq!(
            f.compile(text, &at).map(|_| ()),
            Err(EngineError::InvalidReference),
            "{text}"
        );
    }
    // A name found without case is still found (R87), and an allowed name
    // nobody has taken yet waits for its block.
    assert_eq!(f.round("='SALES BY REGION'!B3"), "='Sales by region'!B3");
    assert_eq!(f.round("='New block'!B3"), "='New block'!B3");
}

#[test]
fn r41_a_row_of_zero_answers_invalid_reference() {
    // Gate 5: `A0` and `A01` have a cell's shape, and rows start at 1.
    let mut f = fixture();
    let at = f.cell(f.revenue, 0, 0);
    for text in ["=A0", "=A01", "=$A$0", "=Revenue!A0", "=A0:B2", "=A1:B02"] {
        assert_eq!(
            f.compile(text, &at).map(|_| ()),
            Err(EngineError::InvalidReference),
            "{text}"
        );
    }
}

#[test]
fn brackets_on_nothing_yet_are_stored_as_written() {
    // Gate 5: a missing key or a blank cell may later hold a List, so `[n]`
    // and `[Field]` on it are stored as written, like `.key`.
    let mut f = fixture();
    let at = f.cell(f.revenue, 0, 0);
    assert_eq!(f.round("=Chart1.series[2]"), "=Chart1.series[2]");
    assert_eq!(f.round("=Chart1.series[Name][1]"), "=Chart1.series[Name][1]");
    assert_eq!(f.round_at("=D9[1]", &at), "=D9[1]");
    assert_eq!(f.round_at("=D9[1][2].x", &at), "=D9[1][2].x");
    // Something that is there and doesn't take brackets is still refused.
    assert_eq!(f.compile("=B3[1]", &at).map(|_| ()), Err(EngineError::InvalidReference));
}

#[test]
fn r55_a_step_that_stops_fitting_is_written_ref_and_kept() {
    // Gate 5: the text shows `#REF!` while the value doesn't take the
    // step; the stored steps stay, so putting the value back restores it.
    let mut f = fixture();
    let at = f.property(f.notes, "x");
    let boxed = block(&mut f.doc, "Box", Some(Grid::new().into()));
    let formula = f.compile("=Box!D9[1]+Box!D9.note+Box!D9", &at).unwrap();
    assert_eq!(f.text(&formula, &at), "=Box!D9[1]+Box!D9.note+Box!D9");
    let mut grid = Grid::new();
    grid.set(8, 3, number(4.0)).unwrap();
    f.doc.set_property(boxed, DATA, Slot::new(grid.into())).unwrap();
    assert_eq!(f.text(&formula, &at), "=#REF!+#REF!+Box!D9");
    // Box stops being a Grid: its cells don't fit either.
    f.doc.set_property(boxed, DATA, number(1.0)).unwrap();
    assert_eq!(f.text(&formula, &at), "=#REF!+#REF!+#REF!");
    f.doc.set_property(boxed, DATA, Slot::new(Grid::new().into())).unwrap();
    assert_eq!(f.text(&formula, &at), "=Box!D9[1]+Box!D9.note+Box!D9");
}

#[test]
fn r90_the_deepest_formula_fits_a_small_stack() {
    // Gate 5: the wasm stack is 1 MiB. The deepest formula the limit allows,
    // with every operator level inside each of its 64 levels, reads, keys and
    // prints within a quarter of that in a release build (the wasm build),
    // and within all of it in a debug build.
    let worst = format!("={}1{}", "(1=1&1+1*1^-".repeat(32), ")".repeat(32));
    let stack = if cfg!(debug_assertions) { 1024 } else { 256 } * 1024;
    std::thread::Builder::new()
        .stack_size(stack)
        .spawn(move || {
            let mut f = fixture();
            let at = f.property(f.notes, "x");
            let formula = f.compile(&worst, &at).unwrap();
            assert_eq!(f.text(&formula, &at), worst);
            assert_eq!(
                f.compile(&format!("=-{}", &worst[1..]), &at).map(|_| ()),
                Err(EngineError::TooDeep)
            );
        })
        .unwrap()
        .join()
        .unwrap();
}

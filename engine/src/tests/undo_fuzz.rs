//! R100–R105, step 8 "done when": random documents and random transactions
//! of every operation kind, then every record undone and redone. After each
//! step the document must equal, exactly, the one it was before (undo) or
//! after (redo) that transaction: inputs, styles, structure, ids, and
//! recalculated results (`fingerprint`).
//!
//! `cargo test undo_fuzz` runs a short pass. Set `UNDO_FUZZ=<documents>` for
//! a longer one.

use super::PushRow;
use super::fingerprint::fingerprint;
use super::recalc::functions;
use crate::document::{DATA, LAYOUT};
use crate::*;

pub(super) struct Random(pub(super) u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    pub(super) fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    pub(super) fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len() as u64) as usize]
    }

    pub(super) fn chance(&mut self, n: u64) -> bool {
        self.below(n) == 0
    }
}

const FORMULAS: &[&str] = &[
    "=A1+1",
    "=TESTSUM(A1:B4)",
    "=TESTSUM($A$2:C3)*2",
    "=Beta!A1&\"x\"",
    "=Gamma.score+1",
    "=Rates+A2",
    "=Later1*2",
    "=Delta!B2",
    "=TESTSPILL(TESTSEQ(2))",
    "=TESTSUM(Gamma.orders[Qty])",
    "=TESTIF(A1>2,B1,C1)",
    "=[\"a\", 2, TRUE]",
    "=TESTNOW()",
    "=B2",
    "=1+",
];

/// Formulas that read the Tables' rows (R240), for the richer document.
const TABLE_FORMULAS: &[&str] = &[
    "=TESTSUM(Gamma.orders[Qty])",
    "=TESTSUM(Gamma.orders[Total])+1",
    "=Gamma.orders[Total][2]",
    "=TESTSUM(Gamma.box.lines[Qty])",
    "=TESTSUM(Stock[Total])",
];

/// Same-row formulas (R153) for a cell of `orders`, of the Table inside an
/// Object, and of a block that is a Table, where `[@Qty]` needs no name.
const ROW_FORMULAS: [&[&str]; 3] = [
    &["=Gamma.orders[@Qty]*2", "=Gamma.orders[@Name]&\"!\""],
    &["=Gamma.box.lines[@Qty]*2", "=Gamma.box.lines[@Qty]+Beta!A1"],
    &[
        "=[@Qty]*2",
        "=[@Qty]+Beta!A1",
        "=TESTSUM(Stock[Qty])",
        // R241: its neighbours, and the opening row above the first (R242).
        "=PREVIOUS([@Total])+[@Qty]",
        "=PREVIOUS([@Qty], 2)+NEXT([@Qty])",
        "=NEXT([@Total])+PREVIOUS([@Qty])",
    ],
];

/// Formulas for a calculated field (R239) that read other blocks: cells that
/// lines and moves shift, a name not there yet, and one that doesn't read.
const FIELD_FORMULAS: &[&str] = &[
    "=Beta!A1+1",
    "=TESTSUM(Alpha!A1:B4)",
    "=TESTSUM(Beta!$A$2:C3)*2",
    "=Later1*2",
    "=Rates+Alpha!B2",
    "=Delta!B2",
    "=Gamma.score+1",
    "=1+",
];

const NAMES: &[&str] = &["Delta", "Rates", "Later1", "Alpha", "Epsilon", "bad name!", "Beta"];

/// Names for copies (R138): new ones, and some taken or refused.
const COPIES: &[&str] = &["Copy", "Copy2", "Copy3", "Delta", "Later1", "COPY", "this"];

fn message(text: &str) -> Object {
    let mut message = Object::new();
    for (key, value) in [
        ("content", text),
        ("person", "Siffra"),
        ("timestamp", "2026-11-03T05:00:00"),
    ] {
        message.set(key, Slot::new(Value::text(value))).unwrap();
    }
    message
}

fn object(pairs: &[(&str, f64)]) -> Object {
    let mut object = Object::new();
    for (key, n) in pairs {
        object.set(key, Slot::new(Value::number(*n))).unwrap();
    }
    object
}

/// What the generator knows about the document.
pub(super) struct World {
    data: KeyId,
    keys: Vec<KeyId>,
    info: KeyId,
    x: KeyId,
    orders: KeyId,
    matrix: KeyId,
    gamma: BlockId,
    /// The Tables of the richer document (R240), in `ROW_FORMULAS`' order:
    /// `orders`, one inside an Object (`Gamma.box.lines`) and the block
    /// `Stock`. Their rows have styles, heights, nested Lists and same-row
    /// formulas. Empty for the seeds pinned before them, which replay the
    /// transactions they were found with.
    tables: Vec<Address>,
}

impl World {
    fn blocks(doc: &Document) -> Vec<BlockId> {
        doc.blocks().map(|(id, _)| id).collect()
    }

    fn grids(doc: &Document) -> Vec<BlockId> {
        doc.blocks()
            .filter(|(_, block)| matches!(block.get(DATA).and_then(Slot::value), Some(Value::Grid(_))))
            .map(|(id, _)| id)
            .collect()
    }

    fn cell(&self, random: &mut Random, doc: &Document) -> Address {
        self.cell_in(random, doc, 20)
    }

    /// A cell of a Grid, or one time in `odd` of a block that may not be one.
    fn cell_in(&self, random: &mut Random, doc: &Document, odd: u64) -> Address {
        let grids = World::grids(doc);
        let block = if grids.is_empty() || random.chance(odd) {
            BlockId(random.below(8))
        } else {
            *random.pick(&grids)
        };
        Address::block(block)
            .then(Step::Key(self.data))
            .then(Step::Cell(random.below(7) as u32, random.below(5) as u32))
    }

    /// A slot address: mostly Grid cells, sometimes properties.
    fn slot(&self, random: &mut Random, doc: &Document) -> Address {
        match random.below(6) {
            0 => Address::block(self.gamma).then(Step::Key(*random.pick(&self.keys))),
            1 => Address::block(self.gamma)
                .then(Step::Key(self.info))
                .then(Step::Key(self.x)),
            2 if !doc.names.is_empty() => {
                let ids: Vec<NameId> = doc.names.keys().copied().collect();
                Address::name(*random.pick(&ids))
            }
            _ => self.cell(random, doc),
        }
    }

    fn table(&self) -> Address {
        Address::block(self.gamma).then(Step::Key(self.orders))
    }

    /// Whether one of the operations sets a field's formula, or changes the
    /// rows or a cell of a Table that has one (R239).
    pub(super) fn touches_calculated(&self, doc: &Document, operations: &[Operation]) -> bool {
        let has = |table: &Address| {
            doc.peek(table)
                .as_ref()
                .and_then(Slot::value)
                .is_some_and(|value| matches!(value, Value::Table(t) if t.field_formulas().next().is_some()))
        };
        operations.iter().any(|operation| match operation {
            Operation::SetFieldFormula { .. } => true,
            Operation::InsertRows { table, .. }
            | Operation::DeleteRows { table, .. }
            | Operation::SortRows { table, .. }
            | Operation::ReorderRows { table, .. }
            | Operation::DeleteFields { table, .. } => has(table),
            Operation::SetValue { at, .. } | Operation::SetFormula { at, .. } | Operation::SetStyle { at, .. } => {
                at.path.split_last().is_some_and(|(_, path)| {
                    has(&Address {
                        root: at.root,
                        path: path.to_vec(),
                    })
                })
            }
            _ => false,
        })
    }

    /// Two to six operations on a Table's rows and cells in one transaction
    /// (R240).
    pub(super) fn row_operations(&self, random: &mut Random, doc: &Document) -> Vec<Operation> {
        (0..random.below(5) + 2)
            .map(|_| {
                let kind = [22, 22, 23, 24, 25, 46, 47, 48][random.below(8) as usize];
                self.row_operation(random, doc, kind)
            })
            .collect()
    }

    /// One of the kinds that change a Table's rows (R240), aimed at the rows
    /// and fields it has now: some positions past the end, some rows of the
    /// wrong length and some orders that miss a row.
    fn row_operation(&self, random: &mut Random, doc: &Document, kind: u64) -> Operation {
        let which = random.below(self.tables.len() as u64) as usize;
        let table = self.tables[which].clone();
        let formulas = ROW_FORMULAS[which];
        let slot = doc.peek(&table);
        let (rows, fields, calculated) = match slot.as_ref().and_then(Slot::value) {
            Some(Value::Table(now)) => (
                now.row_count(),
                now.fields().iter().map(|field| field.id).collect::<Vec<_>>(),
                now.calculated_positions(),
            ),
            _ => (3, vec![FieldId(0), FieldId(1)], Vec::new()),
        };
        let field = |random: &mut Random| {
            if fields.is_empty() || random.chance(15) {
                FieldId(random.below(6) as u32)
            } else {
                *random.pick(&fields)
            }
        };
        match kind {
            22 => Operation::InsertRows {
                at: match random.below(4) {
                    0 => 0,
                    1 => rows,
                    _ => random.below(rows as u64 + 1) as usize,
                },
                rows: (0..random.below(3) + 1)
                    .map(|_| {
                        let cells = if random.chance(20) { 1 } else { fields.len() };
                        (0..cells)
                            .map(|position| {
                                let cell = table_cell(random, formulas);
                                // R239: a calculated cell is left blank, and
                                // now and then isn't, which is refused.
                                if calculated.contains(&position) && !random.chance(20) {
                                    Slot {
                                        input: Input::Value(Value::Empty),
                                        ..cell
                                    }
                                } else {
                                    cell
                                }
                            })
                            .collect()
                    })
                    .collect(),
                table,
            },
            23 => {
                let at = random.below(rows as u64 + 1) as usize;
                Operation::DeleteRows {
                    table,
                    at: if random.chance(8) { 0 } else { at },
                    count: if random.chance(8) {
                        rows
                    } else {
                        random.below(3) as usize
                    },
                }
            }
            24 => Operation::SortRows {
                table,
                field: field(random),
                descending: random.chance(2),
            },
            25 if random.chance(2) => {
                let mut order: Vec<usize> = (0..rows).collect();
                for at in (1..rows).rev() {
                    order.swap(at, random.below(at as u64 + 1) as usize);
                }
                if random.chance(20) {
                    order.pop();
                }
                Operation::ReorderRows { table, order }
            }
            25 => Operation::SetFilters {
                table,
                filters: (0..random.below(3)).map(|_| filter(random, &field)).collect(),
            },
            47 => {
                let (axis, line) = (Axis::Rows, random.below(rows as u64 + 1) as u32);
                if random.chance(2) {
                    let style = [None, Some(StyleId(1)), Some(StyleId(2))][random.below(3) as usize];
                    Operation::SetLineStyle {
                        at: table,
                        axis,
                        line,
                        style,
                    }
                } else {
                    let size = [None, Some(6), Some(9)][random.below(3) as usize];
                    Operation::SetLineSize {
                        at: table,
                        axis,
                        line,
                        size,
                    }
                }
            }
            // R239: a formula set, changed or taken away.
            48 => Operation::SetFieldFormula {
                table,
                field: field(random),
                text: match random.below(6) {
                    0 | 1 => None,
                    2 | 3 => Some(random.pick(formulas).to_string()),
                    _ => Some(random.pick(FIELD_FORMULAS).to_string()),
                },
            },
            _ => {
                let at = table.then(Step::Field(field(random), random.below(rows as u64 + 1) as u32));
                match random.below(6) {
                    0 => Operation::SetFormula {
                        at,
                        text: random.pick(formulas).to_string(),
                    },
                    1 => Operation::SetStyle {
                        at,
                        style: [None, Some(StyleId(1)), Some(StyleId(2))][random.below(3) as usize],
                    },
                    2 => Operation::SetValidation {
                        at,
                        validation: [None, Some(ValidationId(1))][random.below(2) as usize],
                    },
                    3 => Operation::AddComment {
                        anchor: at,
                        message: message("row"),
                    },
                    4 => Operation::SetValue {
                        at,
                        value: nested(random),
                    },
                    _ => Operation::SetValue {
                        at,
                        value: Value::number(random.below(9) as f64),
                    },
                }
            }
        }
    }

    pub(super) fn operation(&self, random: &mut Random, doc: &Document, kind: u64) -> Operation {
        if !self.tables.is_empty() {
            if matches!(kind, 22..=25 | 46..=48) {
                return self.row_operation(random, doc, kind);
            }
            if kind == 1 && random.chance(5) {
                return Operation::SetFormula {
                    at: self.cell(random, doc),
                    text: random.pick(TABLE_FORMULAS).to_string(),
                };
            }
        }
        // R242: the opening row of `Stock`, whole or one entry of it.
        if kind == 2
            && random.chance(2)
            && let (Some(stock), Some(opening)) = (self.tables.last(), doc.keys().id("_opening"))
        {
            let row = Address {
                root: stock.root,
                path: vec![Step::Key(opening)],
            };
            let entry = ["f0", "f1", "f2"][random.below(3) as usize];
            return match doc.keys().id(entry) {
                Some(key) if random.chance(2) => Operation::SetProperty {
                    at: row.then(Step::Key(key)),
                    slot: Slot::new(Value::number(random.below(90) as f64)),
                },
                _ if random.chance(6) => Operation::RemoveProperty { at: row },
                _ => {
                    let mut entries = Object::new();
                    entries
                        .set(entry, Slot::new(Value::number(random.below(90) as f64)))
                        .unwrap();
                    Operation::SetProperty {
                        at: row,
                        slot: Slot::new(entries.into()),
                    }
                }
            };
        }
        let blocks = World::blocks(doc);
        let block = if blocks.is_empty() || random.chance(15) {
            BlockId(random.below(10))
        } else {
            *random.pick(&blocks)
        };
        let grid = {
            let grids = World::grids(doc);
            if grids.is_empty() { block } else { *random.pick(&grids) }
        };
        let name = || -> NameId {
            let ids: Vec<NameId> = doc.names.keys().copied().collect();
            ids.first().copied().unwrap_or(NameId(7))
        };
        let sheet = doc.sheets().first().map_or(SheetId(9), |sheet| sheet.id);
        let any_sheet = |random: &mut Random| -> SheetId {
            if doc.sheets().is_empty() || random.chance(8) {
                SheetId(9)
            } else {
                random.pick(doc.sheets()).id
            }
        };
        let comment = doc.comments().next().map_or(CommentId(9), |(id, _)| id);
        let axis = if random.chance(2) { Axis::Rows } else { Axis::Columns };
        match kind {
            0 => Operation::SetValue {
                at: self.slot(random, doc),
                value: match random.below(4) {
                    0 => Value::Empty,
                    1 => Value::text("t"),
                    _ => Value::number(random.below(5) as f64),
                },
            },
            // R153: a same-row reference in a Table cell, now and then.
            1 if random.chance(8) => Operation::SetFormula {
                at: self.table().then(Step::Field(
                    crate::table::FieldId(random.below(3) as u32),
                    random.below(3) as u32,
                )),
                text: ["=Gamma.orders[@Qty]*2", "=Gamma.orders[@Name]&\"!\""][random.below(2) as usize].to_string(),
            },
            1 => Operation::SetFormula {
                at: self.slot(random, doc),
                text: random.pick(FORMULAS).to_string(),
            },
            2 => Operation::SetProperty {
                at: Address::block(block).then(Step::Key(*random.pick(&self.keys))),
                slot: Slot::new(Value::number(random.below(9) as f64)),
            },
            // R159: a third of them rename a key, some to a name taken.
            3 if random.chance(3) => Operation::RenameProperty {
                at: if random.chance(3) {
                    Address::block(self.gamma)
                        .then(Step::Key(self.info))
                        .then(Step::Key(self.x))
                } else {
                    Address::block(block).then(Step::Key(*random.pick(&self.keys)))
                },
                name: doc.keys().spelling(*random.pick(&self.keys)).unwrap_or("k").to_string(),
            },
            3 => Operation::RemoveProperty {
                at: if random.chance(2) {
                    Address::block(self.gamma)
                        .then(Step::Key(self.info))
                        .then(Step::Key(self.x))
                } else {
                    Address::block(block).then(Step::Key(*random.pick(&self.keys)))
                },
            },
            4 => Operation::SetStyle {
                at: self.slot(random, doc),
                style: [None, Some(StyleId(1)), Some(StyleId(2)), Some(StyleId(9))][random.below(4) as usize],
            },
            5 => Operation::SetValidation {
                at: self.slot(random, doc),
                validation: [None, Some(ValidationId(1)), Some(ValidationId(7))][random.below(3) as usize],
            },
            6 => Operation::AddBlock,
            7 => Operation::RenameBlock {
                block,
                name: random.pick(NAMES).to_string(),
            },
            8 => Operation::MoveBlock {
                block,
                layout: Value::from(object(&[("x", random.below(9) as f64)])),
            },
            9 => Operation::RemoveBlock { block },
            10 => Operation::AddName {
                name: random.pick(NAMES).to_string(),
                content: if random.chance(2) {
                    Named::Value(Slot::new(Value::number(random.below(9) as f64)))
                } else {
                    Named::Reference(Reference::new(self.cell(random, doc)))
                },
            },
            11 => Operation::ChangeName {
                name: name(),
                content: Named::Value(Slot::new(Value::number(random.below(9) as f64))),
            },
            12 => Operation::RenameName {
                name: name(),
                to: random.pick(NAMES).to_string(),
            },
            13 => Operation::RemoveName { name: name() },
            14 => Operation::AddSheet {
                name: random.pick(&["One", "Two", "one", " "]).to_string(),
            },
            15 => Operation::RenameSheet {
                sheet,
                name: random.pick(&["Uno", "Two", "One"]).to_string(),
            },
            16 => Operation::RemoveSheet { sheet },
            17 => Operation::AddComment {
                anchor: self.cell(random, doc),
                message: message("look"),
            },
            18 => Operation::AddMessage {
                comment,
                message: if random.chance(5) {
                    Object::new()
                } else {
                    message("again")
                },
            },
            19 if random.chance(2) => Operation::SetComment {
                comment,
                object: {
                    let mut object = Object::new();
                    let messages = if random.chance(5) {
                        List::new()
                    } else {
                        List::from_slots([Slot::new(message("edited").into())]).unwrap()
                    };
                    object.set("messages", Slot::new(messages.into())).unwrap();
                    object
                },
            },
            19 => Operation::RemoveComment { comment },
            20 => Operation::InsertLines {
                block: grid,
                axis,
                at: random.below(6) as u32,
                count: random.below(3) as u32 + 1,
            },
            21 => Operation::DeleteLines {
                block: grid,
                axis,
                at: random.below(6) as u32,
                count: random.below(3) as u32 + 1,
            },
            22 => Operation::InsertRows {
                table: self.table(),
                at: random.below(3) as usize,
                rows: vec![vec![
                    Slot::new(Value::text("n")),
                    Slot::new(Value::number(random.below(9) as f64)),
                ]],
            },
            23 => Operation::DeleteRows {
                table: self.table(),
                at: random.below(3) as usize,
                count: 1,
            },
            24 => Operation::SortRows {
                table: self.table(),
                field: FieldId(random.below(2) as u32),
                descending: random.chance(2),
            },
            // R155: half of them filters, some on fields not there or
            // with values that don't fit.
            25 if random.chance(2) => {
                let field = |random: &mut Random| FieldId(random.below(3) as u32);
                Operation::SetFilters {
                    table: self.table(),
                    filters: (0..random.below(3)).map(|_| filter(random, &field)).collect(),
                }
            }
            25 => Operation::ReorderRows {
                table: self.table(),
                order: vec![1, 0, 2],
            },
            26 => {
                let (r, c) = (random.below(5) as u32, random.below(4) as u32);
                // R149: between Grids mostly, and any block's data now and
                // then (a Table, a List or an Array among them).
                let all: Vec<BlockId> = doc.blocks().map(|(id, _)| id).chain([grid]).collect();
                let grids: Vec<BlockId> = World::grids(doc).into_iter().chain([grid]).collect();
                let any = |random: &mut Random| {
                    let from = if random.chance(3) { &all } else { &grids };
                    *random.pick(from)
                };
                let (from, to) = (any(random), any(random));
                let (rows, columns) = ((r, r + random.below(3) as u32), (c, c + random.below(2) as u32));
                let at = (random.below(6) as u32, random.below(5) as u32);
                // R154: half of them a move, as cut and paste.
                if random.chance(2) {
                    Operation::MoveCells {
                        from,
                        rows,
                        columns,
                        to,
                        at,
                    }
                } else {
                    Operation::CopyCells {
                        from,
                        rows,
                        columns,
                        to,
                        at,
                    }
                }
            }
            27 => Operation::AddStyle {
                look: LookParts {
                    fill: Some(object(&[("n", random.below(4) as f64)])),
                    ..LookParts::default()
                },
            },
            28 => Operation::AddValidation {
                object: if random.chance(2) {
                    // R152: a rule with a formula follows line shifts.
                    let mut rule = object(&[("n", 1.0)]);
                    let _ = rule.set("allow", Slot::new(Value::text("decimal")));
                    let _ = rule.set("op", Slot::new(Value::text("at_least")));
                    let text = ["=$A1", "=B2", "=Beta!$A$1", "=TESTSUM($A$1:B3)"][random.below(4) as usize];
                    let _ = rule.set("value", super::wire::formula_text(text));
                    rule
                } else {
                    object(&[("n", random.below(4) as f64)])
                },
            },
            29 => Operation::SetLineStyle {
                at: self.lined(random, grid),
                axis,
                line: random.below(5) as u32,
                style: [None, Some(StyleId(1)), Some(StyleId(2)), Some(StyleId(9))][random.below(4) as usize],
            },
            30 => Operation::SetLineSize {
                at: self.lined(random, grid),
                axis,
                line: random.below(5) as u32,
                size: [None, Some(0), Some(6), Some(9)][random.below(4) as usize],
            },
            31 => Operation::SetProperty {
                at: Address::block(block).then(Step::Key(self.data)),
                slot: Slot::new(Grid::new().into()),
            },
            // A List whose formulas read its other items, and
            // sometimes their own (a true cycle).
            33 => {
                let item = |text: String| super::wire::formula_text(&text);
                let list = crate::list::List::from_slots([
                    Slot::new(Value::number(random.below(9) as f64)),
                    item("=this.score[1]*2".into()),
                    item(format!("=this.score[{}]+1", random.below(3) + 1)),
                ])
                .unwrap();
                Operation::SetProperty {
                    at: Address::block(block).then(Step::Key(self.keys[0])),
                    slot: Slot::new(Value::from(list)),
                }
            }
            // R140: a Table's fields; some names are taken or bad, some ids
            // and positions missing, and deleting the last field is refused.
            34 => Operation::InsertField {
                table: self.table(),
                at: random.below(4) as usize,
                name: FIELD_NAMES[random.below(FIELD_NAMES.len() as u64) as usize].into(),
            },
            35 => Operation::DeleteFields {
                table: self.table(),
                fields: (0..random.below(2) + 1)
                    .map(|_| FieldId(random.below(5) as u32))
                    .collect(),
            },
            36 => Operation::RenameField {
                table: self.table(),
                field: FieldId(random.below(5) as u32),
                name: FIELD_NAMES[random.below(FIELD_NAMES.len() as u64) as usize].into(),
            },
            37 => Operation::MoveField {
                table: self.table(),
                field: FieldId(random.below(5) as u32),
                to: random.below(4) as usize,
            },
            // R44: List items in and out; the List's own formulas read its
            // items by position. Some positions are past the end, and some
            // addresses don't hold a List.
            38 => Operation::InsertItems {
                list: self.list_now(random, doc, block),
                at: random.below(4) as usize,
                items: (0..random.below(2) + 1)
                    .map(|_| {
                        if random.chance(3) {
                            super::wire::formula_text(&format!("=this.score[{}]*3", random.below(4) + 1))
                        } else {
                            Slot::new(Value::number(random.below(9) as f64))
                        }
                    })
                    .collect(),
            },
            39 => Operation::DeleteItems {
                list: self.list_now(random, doc, block),
                at: random.below(4) as usize,
                count: random.below(3) as usize,
            },
            // R146: a Grid's row or column, or a field of the Table; the
            // Array and the Table's rows are refused, as are ids not there.
            40 => Operation::SetLineValidation {
                at: self.lined(random, grid),
                axis,
                line: random.below(5) as u32,
                validation: [None, Some(ValidationId(1)), Some(ValidationId(7))][random.below(3) as usize],
            },
            // R204: a small rectangle of a Grid, or of any block, filled a
            // few lines in any direction; some fills run off the edge.
            42 => Operation::Fill {
                block: if random.chance(3) { block } else { grid },
                rows: (random.below(4) as u32, random.below(5) as u32),
                columns: (random.below(3) as u32, random.below(4) as u32),
                to: [FillTo::Down, FillTo::Up, FillTo::Right, FillTo::Left][random.below(4) as usize],
                count: random.below(5) as u32,
                mode: [FillMode::Copy, FillMode::Series, FillMode::SeriesFromOne][random.below(3) as usize],
            },
            // R217: a sheet hidden or shown, coloured or cleared, moved to
            // any place, some past the end.
            43 => Operation::SetSheetHidden {
                sheet: any_sheet(random),
                hidden: random.chance(2),
            },
            44 => Operation::SetSheetColor {
                sheet: any_sheet(random),
                color: match random.below(4) {
                    0 => None,
                    1 => Some(String::new()),
                    2 => Some("#2B59F0".to_string()),
                    _ => Some("#C4470B".to_string()),
                },
            },
            45 => Operation::MoveSheet {
                sheet: any_sheet(random),
                to: random.below(doc.sheets().len() as u64 + 1) as usize,
            },
            // R203: one to three blocks copied as a group; some blocks are
            // missing or listed twice, some names taken, repeated or refused.
            41 => Operation::CopyBlocks {
                copies: (0..1 + random.below(3))
                    .map(|_| BlockCopy {
                        block: match random.below(4) {
                            0 => grid,
                            1 => block,
                            _ if blocks.is_empty() => block,
                            _ => *random.pick(&blocks),
                        },
                        name: random.pick(COPIES).to_string(),
                        layout: Value::from(object(&[("x", random.below(9) as f64)])),
                    })
                    .collect(),
            },
            // R138: a Grid with formulas, or any block; some names are taken
            // or refused.
            _ => Operation::CopyBlock {
                block: if random.chance(2) { grid } else { block },
                name: random.pick(COPIES).to_string(),
                layout: Value::from(object(&[("x", random.below(9) as f64)])),
            },
        }
    }

    /// Where kind 33 puts a List: `score` of Gamma or of any block.
    fn listed(&self, random: &mut Random, block: BlockId) -> Address {
        let block = if random.chance(2) { self.gamma } else { block };
        Address::block(block).then(Step::Key(self.keys[0]))
    }

    /// Where kinds 38 and 39 change a List: mostly a `score` that holds one
    /// now, so they aren't left to luck; else as kind 33 puts one.
    fn list_now(&self, random: &mut Random, doc: &Document, block: BlockId) -> Address {
        let lists: Vec<Address> = World::blocks(doc)
            .into_iter()
            .map(|id| Address::block(id).then(Step::Key(self.keys[0])))
            .filter(|at| matches!(doc.peek(at).as_ref().and_then(Slot::value), Some(Value::List(_))))
            .collect();
        if !lists.is_empty() && !random.chance(4) {
            return random.pick(&lists).clone();
        }
        self.listed(random, block)
    }

    /// The address of a value with lines: a Grid, the Table or the Array.
    fn lined(&self, random: &mut Random, grid: BlockId) -> Address {
        match random.below(3) {
            0 => Address::block(grid).then(Step::Key(self.data)),
            1 => self.table(),
            _ => Address::block(self.gamma).then(Step::Key(self.matrix)),
        }
    }
}

/// A random filter (R155), some with a value that doesn't fit its op.
fn filter(random: &mut Random, field: &dyn Fn(&mut Random) -> FieldId) -> crate::filters::RowFilter {
    use crate::filters::{FilterOp, RowFilter};
    let op = FilterOp::ALL[random.below(7) as usize];
    let value = match op {
        FilterOp::Filled | FilterOp::Empty if random.chance(4) => Value::number(1.0),
        FilterOp::Filled | FilterOp::Empty => Value::Empty,
        FilterOp::Contains => Value::text("n"),
        _ => Value::number(random.below(9) as f64),
    };
    RowFilter {
        field: field(random),
        op,
        value,
    }
}

/// A List of one or two items, or an Object: a cell that holds more cells.
fn nested(random: &mut Random) -> Value {
    if random.chance(3) {
        return Value::from(object(&[("n", random.below(5) as f64)]));
    }
    let items = (0..random.below(2) + 1).map(|_| Slot::new(Value::number(random.below(9) as f64)));
    Value::from(List::from_slots(items).unwrap())
}

/// A cell of a row to insert: a value, a List, a formula, some with a
/// style or a validation.
fn table_cell(random: &mut Random, formulas: &[&str]) -> Slot {
    let slot = match random.below(6) {
        0 => Slot::empty(),
        1 => Slot::new(Value::text(["n", "m", "N"][random.below(3) as usize])),
        2 => super::wire::formula_text(random.pick(formulas)),
        3 => Slot::new(nested(random)),
        _ => Slot::new(Value::number(random.below(9) as f64)),
    };
    Slot {
        style: random.chance(4).then_some(StyleId(1)),
        validation: random.chance(6).then_some(ValidationId(1)),
        ..slot
    }
}

pub(super) const KINDS: u64 = 49;

/// Names `insert_field` and `rename_field` draw from: `qty` is `Qty` in
/// another spelling, and the last two are refused (R25).
const FIELD_NAMES: [&str; 5] = ["Qty", "Note", "qty", "Price", " bad"];

/// The kinds before `copy_block` joined, for the seeds pinned earlier: they
/// replay the same transactions they were found with.
const KINDS_BEFORE_COPY: u64 = 32;

/// The kinds before the field operations joined (R140), for the seeds pinned
/// before them.
const KINDS_BEFORE_FIELDS: u64 = 34;

/// The kinds there were when the block-removal seed was found, so that seed keeps
/// drawing the same operations.
const KINDS_WITH_FILL: u64 = 43;

/// R108: "add a block and fill it" in one transaction: a block, its Grid, a
/// cell, a look on the cell and on its row, a name for the block.
pub(super) fn add_and_fill(random: &mut Random, world: &World) -> Vec<Operation> {
    let block = BlockId::made_by(0);
    let data = Address::block(block).then(Step::Key(world.data));
    let cell = data
        .clone()
        .then(Step::Cell(random.below(3) as u32, random.below(3) as u32));
    vec![
        Operation::AddBlock,
        Operation::SetProperty {
            at: data.clone(),
            slot: Slot::new(Grid::new().into()),
        },
        Operation::SetFormula {
            at: cell.clone(),
            text: random.pick(FORMULAS).to_string(),
        },
        Operation::AddStyle {
            look: LookParts {
                fill: Some(object(&[("n", random.below(4) as f64)])),
                ..LookParts::default()
            },
        },
        Operation::SetStyle {
            at: cell,
            style: Some(StyleId::made_by(3)),
        },
        Operation::SetLineStyle {
            at: data,
            axis: Axis::Rows,
            line: random.below(3) as u32,
            style: Some(StyleId::made_by(3)),
        },
        Operation::RenameBlock {
            block,
            name: random.pick(NAMES).to_string(),
        },
    ]
}

/// R108: points some ids at what an earlier operation of the transaction
/// adds, as "new #k"; now and then at one that adds something else, or at
/// none.
pub(super) fn with_new_ids(random: &mut Random, operations: &mut [Operation]) -> bool {
    let before = format!("{operations:?}");
    let kinds: Vec<CommandKind> = operations.iter().map(Operation::kind).collect();
    for (index, operation) in operations.iter_mut().enumerate() {
        if !random.chance(2) {
            continue;
        }
        let mut earlier = |wanted: CommandKind, random: &mut Random| -> Option<usize> {
            if random.chance(12) {
                return Some(random.below(index as u64 + 1) as usize);
            }
            let found: Vec<usize> = (0..index).filter(|&k| kinds[k] == wanted).collect();
            (!found.is_empty()).then(|| *random.pick(&found))
        };
        let block = |at: &mut Address,
                     random: &mut Random,
                     earlier: &mut dyn FnMut(CommandKind, &mut Random) -> Option<usize>| {
            if let (Root::Block(_), Some(k)) = (at.root, earlier(CommandKind::AddBlock, random)) {
                at.root = Root::Block(BlockId::made_by(k));
            }
        };
        match operation {
            Operation::SetValue { at, .. }
            | Operation::SetFormula { at, .. }
            | Operation::SetProperty { at, .. }
            | Operation::SetValidation { at, .. } => block(at, random, &mut earlier),
            Operation::SetStyle { at, style } | Operation::SetLineStyle { at, style, .. } => {
                if random.chance(2) {
                    block(at, random, &mut earlier);
                } else if let Some(k) = earlier(CommandKind::AddStyle, random) {
                    *style = Some(StyleId::made_by(k));
                }
            }
            Operation::RenameBlock { block, .. }
            | Operation::RemoveBlock { block }
            | Operation::MoveBlock { block, .. }
            | Operation::CopyBlock { block, .. }
            | Operation::Fill { block, .. }
            | Operation::InsertLines { block, .. } => {
                if let Some(k) = earlier(CommandKind::AddBlock, random) {
                    *block = BlockId::made_by(k);
                }
            }
            Operation::CopyBlocks { copies } => {
                for copy in copies {
                    if let Some(k) = earlier(CommandKind::AddBlock, random) {
                        copy.block = BlockId::made_by(k);
                    }
                }
            }
            Operation::ChangeName { name, .. }
            | Operation::RenameName { name, .. }
            | Operation::RemoveName { name } => {
                if let Some(k) = earlier(CommandKind::AddName, random) {
                    *name = NameId::made_by(k);
                }
            }
            Operation::RenameSheet { sheet, .. }
            | Operation::RemoveSheet { sheet }
            | Operation::SetSheetHidden { sheet, .. }
            | Operation::SetSheetColor { sheet, .. }
            | Operation::MoveSheet { sheet, .. } => {
                if let Some(k) = earlier(CommandKind::AddSheet, random) {
                    *sheet = SheetId::made_by(k);
                }
            }
            Operation::AddMessage { comment, .. }
            | Operation::RemoveComment { comment }
            | Operation::SetComment { comment, .. } => {
                if let Some(k) = earlier(CommandKind::AddComment, random) {
                    *comment = CommentId::made_by(k);
                }
            }
            _ => {}
        }
        if let Operation::SetValidation { validation, .. } | Operation::SetLineValidation { validation, .. } = operation
            && let Some(k) = earlier(CommandKind::AddValidation, random)
        {
            *validation = Some(ValidationId::made_by(k));
        }
    }
    format!("{operations:?}") != before
}

/// The starting document: Grids `Alpha` and `Beta`, block `Gamma` with
/// properties and a Table, a named item, a sheet, a comment, two looks and a
/// validation, all made through transactions. The Table has same-row
/// formulas, nested Lists, and rows with styles and heights, and another one
/// like it sits inside an Object (R240).
pub(super) fn start(random: &mut Random) -> (Document, World) {
    start_with(random, true)
}

/// `start`, or without the richer Tables, as it was when the earlier seeds
/// were pinned.
fn start_with(random: &mut Random, rich: bool) -> (Document, World) {
    let functions = functions();
    let mut doc = Document::new();
    let run = |doc: &mut Document, operations: Vec<Operation>| {
        doc.apply(Transaction::new(operations), &functions).unwrap().made
    };
    let made = run(
        &mut doc,
        vec![Operation::AddBlock, Operation::AddBlock, Operation::AddBlock],
    );
    let ids: Vec<BlockId> = made
        .iter()
        .filter_map(|made| match made {
            Made::Block(id) => Some(*id),
            _ => None,
        })
        .collect();
    let data = doc.keys.intern(DATA);
    let keys: Vec<KeyId> = ["score", "note", "Tags", LAYOUT]
        .iter()
        .map(|key| doc.keys.intern(key))
        .collect();
    let info = doc.keys.intern("info");
    let x = doc.keys.intern("x");
    let orders = doc.keys.intern("orders");
    let matrix = doc.keys.intern("matrix");
    let holder = doc.keys.intern("box");
    let inner = Address::block(ids[2])
        .then(Step::Key(holder))
        .then(Step::Key(doc.keys.intern("lines")));
    let mut world = World {
        tables: Vec::new(),
        data,
        keys,
        info,
        x,
        orders,
        matrix,
        gamma: ids[2],
    };
    let names: &[&str] = if rich {
        &["Name", "Qty", "Total", "Parts"]
    } else {
        &["Name", "Qty"]
    };
    let mut table = Table::new(names).unwrap();
    for (name, qty) in [("b", 2.0), ("a", 1.0), ("c", 3.0)] {
        let mut row = vec![Slot::new(Value::text(name)), Slot::new(Value::number(qty))];
        if rich {
            row.push(Slot::empty());
            row.push(if name == "a" {
                Slot::new(List::from_slots([Slot::new(Value::number(4.0))]).unwrap().into())
            } else {
                Slot::empty()
            });
        }
        table.push_row(row).unwrap();
    }
    let mut setup = vec![
        Operation::RenameBlock {
            block: ids[0],
            name: "Alpha".into(),
        },
        Operation::RenameBlock {
            block: ids[1],
            name: "Beta".into(),
        },
        Operation::RenameBlock {
            block: ids[2],
            name: "Gamma".into(),
        },
        Operation::SetProperty {
            at: Address::block(ids[2]).then(Step::Key(orders)),
            slot: Slot::new(table.clone().into()),
        },
        Operation::SetProperty {
            at: Address::block(ids[2]).then(Step::Key(matrix)),
            slot: Slot::new(Array::new(3, 2).unwrap().into()),
        },
        Operation::SetProperty {
            at: Address::block(ids[2]).then(Step::Key(info)),
            slot: Slot::new(Value::from(object(&[("x", 1.0)]))),
        },
        Operation::AddSheet { name: "One".into() },
        Operation::AddStyle {
            look: LookParts {
                fill: Some(object(&[("n", 1.0)])),
                ..LookParts::default()
            },
        },
        Operation::AddStyle {
            look: LookParts {
                fill: Some(object(&[("n", 2.0)])),
                ..LookParts::default()
            },
        },
        Operation::AddValidation {
            object: object(&[("n", 1.0)]),
        },
    ];
    for &block in &ids[..2] {
        setup.push(Operation::SetProperty {
            at: Address::block(block).then(Step::Key(data)),
            slot: Slot::new(Grid::new().into()),
        });
    }
    if rich {
        let stock = BlockId::made_by(setup.len());
        let mut held = Object::new();
        held.set("lines", Slot::new(table.clone().into())).unwrap();
        setup.extend([
            Operation::AddBlock,
            Operation::RenameBlock {
                block: stock,
                name: "Stock".into(),
            },
            Operation::SetProperty {
                at: Address::block(stock).then(Step::Key(data)),
                slot: Slot::new(table.into()),
            },
            Operation::SetProperty {
                at: Address::block(ids[2]).then(Step::Key(holder)),
                slot: Slot::new(held.into()),
            },
        ]);
        let tables = [world.table(), inner, Address::block(stock).then(Step::Key(data))];
        for (at, formulas) in tables.iter().zip(ROW_FORMULAS) {
            setup.extend((0..3).map(|row| Operation::SetFormula {
                at: at.clone().then(Step::Field(FieldId(2), row)),
                text: formulas[0].into(),
            }));
            setup.push(Operation::SetLineStyle {
                at: at.clone(),
                axis: Axis::Rows,
                line: 0,
                style: Some(StyleId(1)),
            });
            setup.push(Operation::SetLineSize {
                at: at.clone(),
                axis: Axis::Rows,
                line: 1,
                size: Some(6),
            });
        }
        world.tables = tables.to_vec();
    }
    for made in run(&mut doc, setup) {
        if let (Made::Block(stock), Some(table)) = (made, world.tables.last_mut()) {
            table.root = Root::Block(stock);
        }
    }
    let mut filling = Vec::new();
    for _ in 0..12 {
        let at = world.cell_in(random, &doc, u64::MAX);
        filling.push(if random.chance(3) {
            Operation::SetFormula {
                at,
                text: random.pick(&FORMULAS[..FORMULAS.len() - 1]).to_string(),
            }
        } else {
            Operation::SetValue {
                at,
                value: Value::number(random.below(9) as f64),
            }
        });
    }
    if rich {
        filling.push(Operation::SetFormula {
            at: world.cell_in(random, &doc, u64::MAX),
            text: random.pick(TABLE_FORMULAS).to_string(),
        });
    }
    // R239: some of the Tables start with a calculated field.
    for (table, formulas) in world.tables.iter().zip(ROW_FORMULAS) {
        if random.chance(2) {
            filling.push(Operation::SetFieldFormula {
                table: table.clone(),
                field: FieldId(2),
                text: Some(random.pick(formulas).to_string()),
            });
        }
    }
    filling.push(Operation::AddComment {
        anchor: world.cell_in(random, &doc, u64::MAX),
        message: message("first"),
    });
    run(&mut doc, filling);
    (doc, world)
}

/// A spill feeding itself answers `unspecified` when a spill feeds itself, and the answer may
/// depend on history until it is ruled: such documents are set aside.
pub(super) fn feeds_back(print: &str) -> bool {
    print.contains("Unspecified(SpillEdges)")
}

#[derive(Default)]
struct Found {
    documents: u64,
    applied: u64,
    refused: u64,
    /// Applied operations of each kind, by kind.
    kinds: Vec<u64>,
    /// Applied operations on a Table's rows (R240): rows inserted, deleted,
    /// sorted and reordered, and filters set.
    rows: [u64; 5],
    /// Applied transactions that touched a calculated field (R239): its
    /// formula, or a row or cell of its Table.
    calculated: u64,
    set_aside: u64,
    fresh: u64,
    filled: u64,
    mismatches: Vec<String>,
    shown: Vec<String>,
}

impl Found {
    fn add(&mut self, other: Found) {
        self.documents += other.documents;
        self.applied += other.applied;
        self.refused += other.refused;
        self.set_aside += other.set_aside;
        self.calculated += other.calculated;
        self.fresh += other.fresh;
        self.filled += other.filled;
        self.kinds.resize(KINDS as usize, 0);
        for (sum, n) in self.kinds.iter_mut().zip(other.kinds) {
            *sum += n;
        }
        for (sum, n) in self.rows.iter_mut().zip(other.rows) {
            *sum += n;
        }
        self.mismatches.extend(other.mismatches);
    }
}

/// Runs seeds 1 to `documents` on every core and answers what each thread
/// found, in the order of its first seed.
pub(super) fn on_every_core<T: Default + Send>(documents: u64, run: impl Fn(u64, &mut T) + Sync) -> Vec<T> {
    let cores = std::thread::available_parallelism().map_or(1, usize::from) as u64;
    let run = &run;
    std::thread::scope(|scope| {
        let threads: Vec<_> = (0..cores)
            .map(|core| {
                scope.spawn(move || {
                    let mut found = T::default();
                    for seed in (1 + core..=documents).step_by(cores as usize) {
                        run(seed, &mut found);
                    }
                    found
                })
            })
            .collect();
        threads.into_iter().map(|thread| thread.join().unwrap()).collect()
    })
}

fn run_one(seed: u64, transactions: u64, found: &mut Found) {
    run_kinds(seed, transactions, found, KINDS);
}

fn run_kinds(seed: u64, transactions: u64, found: &mut Found, kinds_drawn: u64) {
    let functions = functions();
    let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let rich = kinds_drawn == KINDS;
    let (mut doc, world) = start_with(&mut random, rich);
    let mut prints = vec![fingerprint(&mut doc)];
    let mut records = Vec::new();
    for _ in 0..transactions {
        let count = random.below(4) + 1;
        let mut operations = Vec::new();
        let mut kinds = Vec::new();
        for _ in 0..count {
            let kind = random.below(kinds_drawn);
            kinds.push(kind);
            operations.push(world.operation(&mut random, &doc, kind));
        }
        let filling = random.chance(10);
        if filling {
            operations = add_and_fill(&mut random, &world);
            kinds.clear();
        }
        if rich && !filling && random.chance(5) {
            operations = world.row_operations(&mut random, &doc);
            kinds.clear();
        }
        let fresh = with_new_ids(&mut random, &mut operations) || filling;
        let mut rows = [0; 5];
        for operation in &operations {
            match operation {
                Operation::InsertRows { .. } => rows[0] += 1,
                Operation::DeleteRows { .. } => rows[1] += 1,
                Operation::SortRows { .. } => rows[2] += 1,
                Operation::ReorderRows { .. } => rows[3] += 1,
                Operation::SetFilters { .. } => rows[4] += 1,
                _ => {}
            }
        }
        let calculated = world.touches_calculated(&doc, &operations);
        let before = prints.last().unwrap().clone();
        let counters = doc.counters();
        let shown = format!("{operations:?}");
        match doc.apply(Transaction::new(operations), &functions) {
            Ok(applied) => {
                found.shown.push(shown);
                found.applied += 1;
                found.fresh += u64::from(fresh);
                found.calculated += u64::from(calculated);
                found.filled += u64::from(filling);
                for (sum, n) in found.rows.iter_mut().zip(rows) {
                    *sum += n;
                }
                for kind in kinds {
                    found.kinds.resize(KINDS as usize, 0);
                    found.kinds[kind as usize] += 1;
                }
                records.push(applied.record);
                let print = fingerprint(&mut doc);
                // Every result is what a recalculation from nothing
                // gives, so a later refusal's recalculation has nothing to
                // correct.
                if !feeds_back(&print)
                    && let Some(wrong) = unlike_fresh(&doc, &print, &functions)
                {
                    found.mismatches.push(format!(
                        "seed {seed}: results differ from a fresh recalculation:\n{wrong}\n{shown_last}",
                        shown_last = found.shown.last().map_or("", String::as_str)
                    ));
                    return;
                }
                prints.push(print);
            }
            Err(error) => {
                found.refused += 1;
                let now = fingerprint(&mut doc);
                if doc.counters() != counters {
                    found
                        .mismatches
                        .push(format!("seed {seed}: refused ({error:?}) but used up ids\n{shown}"));
                    return;
                }
                if now != before {
                    found.mismatches.push(format!(
                        "seed {seed}: refused ({error:?}) but changed:\n{}\n{shown}",
                        diff(&before, &now)
                    ));
                    return;
                }
            }
        }
    }
    if prints.iter().any(|print| feeds_back(print)) {
        found.set_aside += 1;
        return;
    }
    found.documents += 1;
    for (n, record) in records.iter().enumerate().rev() {
        if let Err(error) = doc.undo(record, &functions) {
            found
                .mismatches
                .push(format!("seed {seed}: undo {n} refused: {error:?}"));
            return;
        }
        let now = fingerprint(&mut doc);
        if now != prints[n] {
            found.mismatches.push(format!(
                "seed {seed}: undo {n}:\n{}\n{}",
                diff(&prints[n], &now),
                found.shown[found.shown.len() - records.len() + n]
            ));
            return;
        }
    }
    for (n, record) in records.iter().enumerate() {
        if let Err(error) = doc.redo(record, &functions) {
            found
                .mismatches
                .push(format!("seed {seed}: redo {n} refused: {error:?}"));
            return;
        }
        let now = fingerprint(&mut doc);
        if now != prints[n + 1] {
            found
                .mismatches
                .push(format!("seed {seed}: redo {n}:\n{}", diff(&prints[n + 1], &now)));
            return;
        }
    }
}

/// The lines where `doc`'s results differ from a recalculation from
/// nothing, or `None` when there are none.
fn unlike_fresh(doc: &Document, print: &str, functions: &Functions) -> Option<String> {
    let mut fresh = doc.clone();
    fresh.invalidate();
    fresh.recalc(functions);
    let want = fingerprint(&mut fresh);
    (want != print).then(|| diff(&want, print))
}

/// The lines that differ.
pub(super) fn diff(want: &str, got: &str) -> String {
    let want: Vec<&str> = want.lines().collect();
    let got: Vec<&str> = got.lines().collect();
    let mut out = String::new();
    for line in &want {
        if !got.contains(line) {
            out += &format!("- {line}\n");
        }
    }
    for line in &got {
        if !want.contains(line) {
            out += &format!("+ {line}\n");
        }
    }
    out
}

#[test]
fn r104_random_transactions_undo_and_redo_to_the_same_document() {
    let documents = std::env::var("UNDO_FUZZ")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(300);
    let mut found = Found::default();
    for part in on_every_core(documents, |seed, found| run_one(seed, 12, found)) {
        found.add(part);
    }
    if documents > 300 {
        eprintln!(
            "undo fuzz: {} documents checked, {} set aside (spills feeding themselves), {} transactions applied ({} with \"new #k\", {} adding and filling a block), \
             {} refused and rolled back, operations by kind {:?}, rows inserted {}, deleted {}, sorted {}, reordered {}, \
             filters set {}, {} transactions touching a calculated field, {} mismatches",
            found.documents,
            found.set_aside,
            found.applied,
            found.fresh,
            found.filled,
            found.refused,
            found.kinds,
            found.rows[0],
            found.rows[1],
            found.rows[2],
            found.rows[3],
            found.rows[4],
            found.calculated,
            found.mismatches.len()
        );
        for mismatch in &found.mismatches {
            eprintln!("  {}", mismatch.lines().next().unwrap_or(""));
        }
    }
    let shown = &found.mismatches[..found.mismatches.len().min(2)];
    assert!(found.mismatches.is_empty(), "{}", shown.join("\n"));
    assert!(
        found.fresh > 0 && found.filled > 0,
        "no transaction with \"new #k\" applied"
    );
    assert!(
        found.kinds.len() == KINDS as usize && found.kinds.iter().all(|&n| n > 0),
        "every kind applied: {:?}",
        found.kinds
    );
    assert!(
        found.rows.iter().all(|&n| n * 20 >= documents),
        "too few of a row operation applied: {:?}",
        found.rows
    );
    assert!(
        found.calculated >= documents,
        "too few transactions touched a calculated field: {}",
        found.calculated
    );
}

#[test]
fn seed_11813_a_refusal_after_a_row_delete_changes_nothing() {
    // Found during the graph build (#176): a row delete took a spilling
    // formula away without waking the readers of its spilled cells, and a
    // later refused transaction's recalculation corrected the stale result.
    let mut found = Found::default();
    run_kinds(11813, 12, &mut found, KINDS_BEFORE_COPY);
    assert!(found.mismatches.is_empty(), "{}", found.mismatches.join("\n"));
}

#[test]
fn seed_47585_an_insert_inside_a_spill_and_its_undo() {
    let mut found = Found::default();
    run_kinds(47585, 12, &mut found, KINDS_BEFORE_COPY);
    assert!(found.mismatches.is_empty(), "{}", found.mismatches.join("\n"));
}

#[test]
fn seed_37433_undo_of_a_row_insert_over_copied_cells() {
    let mut found = Found::default();
    run_kinds(37433, 12, &mut found, KINDS_BEFORE_FIELDS);
    assert!(found.mismatches.is_empty(), "{}", found.mismatches.join("\n"));
}

#[test]
fn seed_692_a_removed_block_that_read_itself() {
    // A formula of the removed block read the block itself and left its
    // filing behind; the run took the removal for a full calculation and
    // did not wake the readers of a result that changed.
    let mut found = Found::default();
    run_kinds(692, 12, &mut found, KINDS_WITH_FILL);
    assert!(found.mismatches.is_empty(), "{}", found.mismatches.join("\n"));
}

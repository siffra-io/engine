//! R203: `copy_blocks` duplicates several blocks in one step.
//! Every case goes through the byte API.

use super::copy_block::{
    cell_text, layout, number, property, refused, same_as_fresh, set_cell, set_cell_formula, set_formula, text,
};
use super::fingerprint::fingerprint;
use super::undo_fuzz::Random;
use super::wire::Page;
use crate::*;

fn one(block: BlockId, name: &str) -> BlockCopy {
    BlockCopy {
        block,
        name: name.into(),
        layout: layout(32.0),
    }
}

fn group(copies: &[(BlockId, &str)]) -> Operation {
    Operation::CopyBlocks {
        copies: copies.iter().map(|&(block, name)| one(block, name)).collect(),
    }
}

/// Copies the blocks as a group and answers the copies' ids, in order.
fn copied(page: &mut Page, copies: &[(BlockId, &str)]) -> Vec<BlockId> {
    let made = page.apply(vec![group(copies)]).made;
    assert_eq!(made.len(), copies.len());
    made.into_iter()
        .map(|made| match made {
            Made::Block(id) => id,
            other => panic!("made {other:?}"),
        })
        .collect()
}

/// Summary and the Name `Rate` stand outside every group. Costs and Totals
/// read each other: `Costs!B1 = Totals!A1+1` and `Totals!A1 = Costs!A1*2`.
/// Costs also has a property `total = Costs!A1*3`, a cell that reads
/// `this.total`, and cells that read Summary, `Rate` and a plain cell.
struct Books {
    page: Page,
    summary: BlockId,
    costs: BlockId,
    totals: BlockId,
}

fn books() -> Books {
    let mut page = Page::new();
    let summary = page.grid("Summary", &[(0, 0, "100")]);
    page.apply(vec![Operation::AddName {
        name: "Rate".into(),
        content: Named::Value(Slot::new(Value::number(7.0))),
    }]);
    let costs = page.grid(
        "Costs",
        &[
            (0, 0, "5"),
            (0, 1, "=Totals!A1+1"),
            (0, 3, "=Summary!A1"),
            (0, 4, "=Rate"),
            (0, 5, "=A1+1"),
        ],
    );
    let totals = page.grid(
        "Totals",
        &[(0, 0, "=Costs!A1*2"), (0, 1, "=Costs.total"), (0, 2, "=Totals!A1")],
    );
    let total = property(&mut page, costs, "total");
    set_formula(&mut page, &total, "=Costs!A1*3");
    set_cell_formula(&mut page, costs, 0, 2, "=this.total+Totals!A1");
    Books {
        page,
        summary,
        costs,
        totals,
    }
}

#[test]
fn r203_references_between_copied_blocks_point_at_the_copies() {
    let Books {
        mut page,
        summary,
        costs,
        totals,
    } = books();
    let ids = copied(&mut page, &[(costs, "CostsB"), (totals, "TotalsB")]);
    let (costs_b, totals_b) = (ids[0], ids[1]);
    // Each copy reads the other copy, both ways round, and itself.
    assert_eq!(cell_text(&mut page, costs_b, 0, 1), "=TotalsB!A1+1");
    assert_eq!(cell_text(&mut page, totals_b, 0, 0), "=CostsB!A1*2");
    assert_eq!(cell_text(&mut page, totals_b, 0, 1), "=CostsB.total");
    assert_eq!(cell_text(&mut page, totals_b, 0, 2), "=TotalsB!A1");
    let total = property(&mut page, costs_b, "total");
    assert_eq!(text(&mut page, &total), "=CostsB!A1*3");
    assert_eq!(cell_text(&mut page, costs_b, 0, 2), "=this.total+TotalsB!A1");
    assert_eq!(cell_text(&mut page, costs_b, 0, 5), "=A1+1");
    // Outside the group: the block and the Name stay as they are.
    assert_eq!(cell_text(&mut page, costs_b, 0, 3), "=Summary!A1");
    assert_eq!(cell_text(&mut page, costs_b, 0, 4), "=Rate");
    // The originals are untouched.
    assert_eq!(cell_text(&mut page, costs, 0, 1), "=Totals!A1+1");
    assert_eq!(cell_text(&mut page, totals, 0, 0), "=Costs!A1*2");
    // The copies calculate on their own: an edit in a copy stays there.
    set_cell(&mut page, costs_b, 0, 0, 10.0);
    assert_eq!(number(&page, &page.cell(totals_b, 0, 0)), 20.0);
    assert_eq!(number(&page, &page.cell(costs_b, 0, 1)), 21.0);
    assert_eq!(number(&page, &page.cell(costs_b, 0, 2)), 50.0);
    assert_eq!(number(&page, &page.cell(totals_b, 0, 1)), 30.0);
    assert_eq!(number(&page, &page.cell(totals, 0, 0)), 10.0);
    assert_eq!(number(&page, &page.cell(costs, 0, 1)), 11.0);
    // An edit outside reaches the originals and the copies alike.
    set_cell(&mut page, summary, 0, 0, 1.0);
    assert_eq!(number(&page, &page.cell(costs, 0, 3)), 1.0);
    assert_eq!(number(&page, &page.cell(costs_b, 0, 3)), 1.0);
    same_as_fresh(&mut page);
}

#[test]
fn r203_a_reference_to_a_block_outside_the_group_stays() {
    let Books {
        mut page,
        costs,
        totals,
        ..
    } = books();
    // Only Costs is copied: its reads of Totals stay on Totals, and Totals
    // keeps reading Costs.
    let ids = copied(&mut page, &[(costs, "CostsB")]);
    assert_eq!(cell_text(&mut page, ids[0], 0, 1), "=Totals!A1+1");
    assert_eq!(cell_text(&mut page, ids[0], 0, 2), "=this.total+Totals!A1");
    assert_eq!(cell_text(&mut page, totals, 0, 0), "=Costs!A1*2");
    let total = property(&mut page, ids[0], "total");
    assert_eq!(text(&mut page, &total), "=CostsB!A1*3");
    same_as_fresh(&mut page);
}

#[test]
fn r203_properties_return_and_this_come_along() {
    let Books {
        mut page,
        costs,
        totals,
        ..
    } = books();
    // A bare `Costs` reads its total (R156); Totals reads it bare.
    let key = page.engine.document_mut().keys.intern("_return");
    let returns = Address::block(costs).then(Step::Key(key));
    page.apply(vec![Operation::SetProperty {
        at: returns,
        slot: Slot::new(Value::text("total")),
    }]);
    let note = property(&mut page, costs, "note");
    page.apply(vec![Operation::SetProperty {
        at: note,
        slot: Slot::new(Value::text("checked")),
    }]);
    set_cell_formula(&mut page, totals, 1, 0, "=Costs+1");
    let ids = copied(&mut page, &[(totals, "TotalsB"), (costs, "CostsB")]);
    let (totals_b, costs_b) = (ids[0], ids[1]);
    let doc = page.engine.document();
    let held =
        |block: BlockId, key: &str| format!("{:?}", doc.block(block).unwrap().object().get(key).unwrap().value());
    assert_eq!(held(costs_b, "_return"), held(costs, "_return"));
    assert_eq!(held(costs_b, "note"), held(costs, "note"));
    assert_eq!(cell_text(&mut page, totals_b, 1, 0), "=CostsB+1");
    // `this.total` in the copy is the copy's own total, and the bare
    // reference reads it through the copy's `_return`.
    set_cell(&mut page, costs_b, 0, 0, 2.0);
    assert_eq!(number(&page, &page.cell(costs_b, 0, 2)), 6.0 + 4.0);
    assert_eq!(number(&page, &page.cell(totals_b, 1, 0)), 7.0);
    assert_eq!(number(&page, &page.cell(totals, 1, 0)), 16.0);
    same_as_fresh(&mut page);
}

#[test]
fn r203_the_answer_lists_the_copies_in_order_and_no_new_id_names_them() {
    let Books {
        mut page,
        costs,
        totals,
        ..
    } = books();
    // A block added in the same transaction can be copied as "new #k".
    let new = BlockId::made_by(0);
    let changes = page.apply(vec![
        Operation::AddBlock,
        Operation::RenameBlock {
            block: new,
            name: "Fresh".into(),
        },
        group(&[(totals, "TotalsB"), (new, "FreshB"), (costs, "CostsB")]),
    ]);
    let ids: Vec<BlockId> = changes
        .made
        .iter()
        .map(|made| match made {
            Made::Block(id) => *id,
            other => panic!("made {other:?}"),
        })
        .collect();
    assert_eq!(ids.len(), 4);
    let names = page.engine.document().namespace();
    for (id, name) in ids[1..].iter().zip(["TotalsB", "FreshB", "CostsB"]) {
        assert_eq!(names.owner(name), Some(crate::names::Owner::Block(*id)));
    }
    // The group has no single id: "new #k" can't name it (R108).
    let start = fingerprint(page.engine.document_mut());
    let error = refused(
        &mut page,
        vec![
            group(&[(costs, "CostsC")]),
            Operation::RemoveBlock {
                block: BlockId::made_by(0),
            },
        ],
    );
    assert_eq!(error, EngineError::InvalidReference);
    assert_eq!(fingerprint(page.engine.document_mut()), start);
}

#[test]
fn r203_any_refusal_copies_nothing() {
    let Books {
        mut page,
        costs,
        totals,
        ..
    } = books();
    let start = fingerprint(page.engine.document_mut());
    let cases: [(&[(BlockId, &str)], EngineError); 6] = [
        (&[(costs, "CostsB"), (BlockId(99), "Gone")], EngineError::MissingBlock),
        (&[(costs, "CostsB"), (costs, "CostsC")], EngineError::InvalidReference),
        (&[(costs, "CostsB"), (totals, "Summary")], EngineError::NameTaken),
        (&[(costs, "CostsB"), (totals, "costsb")], EngineError::NameTaken),
        (&[(costs, "CostsB"), (totals, "Rate")], EngineError::NameTaken),
        (&[(costs, "CostsB"), (totals, "TOTALS")], EngineError::InvalidBlockName),
    ];
    for (copies, want) in cases {
        assert_eq!(refused(&mut page, vec![group(copies)]), want, "{copies:?}");
        assert_eq!(fingerprint(page.engine.document_mut()), start, "{copies:?}");
        assert!(!page.engine.document().namespace().is_taken("CostsB"));
    }
    // An empty group copies nothing and is no error.
    assert!(page.apply(vec![group(&[])]).made.is_empty());
    assert_eq!(fingerprint(page.engine.document_mut()), start);
}

#[test]
fn r203_the_group_is_one_undo_step_and_waiting_names_bind() {
    let Books {
        mut page,
        costs,
        totals,
        ..
    } = books();
    // Costs reads a TotalsB nothing holds yet: it binds to the copy,
    // and so does the same formula in Costs' copy.
    set_cell_formula(&mut page, costs, 1, 0, "=TotalsB!A1+1");
    let start = fingerprint(page.engine.document_mut());
    let changes = page.apply(vec![group(&[(costs, "CostsB"), (totals, "TotalsB")])]);
    let [Made::Block(costs_b), Made::Block(totals_b)] = changes.made[..] else {
        panic!("made {:?}", changes.made)
    };
    assert_eq!(number(&page, &page.cell(costs, 1, 0)), 11.0);
    assert_eq!(number(&page, &page.cell(costs_b, 1, 0)), 11.0);
    let after = fingerprint(page.engine.document_mut());
    assert!(matches!(
        page.send(Request::Undo(changes.record.clone())),
        Reply::Undo(Ok(_))
    ));
    assert_eq!(fingerprint(page.engine.document_mut()), start);
    for (id, name) in [(costs_b, "CostsB"), (totals_b, "TotalsB")] {
        assert!(page.engine.document().block(id).is_none());
        assert!(!page.engine.document().namespace().is_taken(name));
    }
    assert!(matches!(page.send(Request::Redo(changes.record)), Reply::Redo(Ok(_))));
    assert_eq!(fingerprint(page.engine.document_mut()), after);
    // The copies are live after redo.
    set_cell(&mut page, costs_b, 0, 0, 1.0);
    assert_eq!(number(&page, &page.cell(totals_b, 0, 0)), 2.0);
    assert_eq!(number(&page, &page.cell(costs, 1, 0)), 3.0);
    same_as_fresh(&mut page);
}

const NAMES: [&str; 5] = ["Alpha", "Beta", "Gamma", "Delta", "Epsilon"];

/// A formula for the fuzz: it reads any block (itself included) by name,
/// as a cell or a property, or `this`, a plain cell or the Name.
fn drawn(random: &mut Random) -> String {
    let name = NAMES[random.below(5) as usize];
    let cell = ["A1", "B2", "C3"][random.below(3) as usize];
    match random.below(7) {
        0 => format!("={name}!{cell}+1"),
        1 => format!("={name}.total*2"),
        2 => format!("={cell}+1"),
        3 => "=this.total+1".to_string(),
        4 => "=Rate+1".to_string(),
        5 => {
            let other = NAMES[random.below(5) as usize];
            format!("={name}!{cell}+{other}!A1")
        }
        _ => format!("={name}!A1:{name}!B2"),
    }
}

/// The text a copy must hold: every copied block's name becomes its copy's.
fn expected(text: &str, copied: &[usize]) -> String {
    let mut text = text.to_string();
    for &index in copied {
        let name = NAMES[index];
        for end in ["!", "."] {
            text = text.replace(&format!("{name}{end}"), &format!("{name}X{end}"));
        }
    }
    text
}

fn fuzz_one(seed: u64) {
    let mut random = Random(seed);
    let mut page = Page::new();
    page.apply(vec![Operation::AddName {
        name: "Rate".into(),
        content: Named::Value(Slot::new(Value::number(7.0))),
    }]);
    let blocks: Vec<BlockId> = NAMES
        .iter()
        .map(|name| page.grid(name, &[(0, 0, "1"), (1, 1, "2"), (2, 2, "3")]))
        .collect();
    // Formulas in cells and in each block's `total`, any block reading any
    // other: chains, self references and cycles (A reads B reads A).
    let mut held: Vec<Vec<(Address, String)>> = vec![Vec::new(); NAMES.len()];
    for (index, &block) in blocks.iter().enumerate() {
        let total = property(&mut page, block, "total");
        let mut places = vec![total];
        for _ in 0..1 + random.below(5) {
            places.push(page.cell(block, 3 + random.below(3) as u32, random.below(3) as u32));
        }
        for at in places {
            let formula = drawn(&mut random);
            set_formula(&mut page, &at, &formula);
            held[index].retain(|(place, _)| *place != at);
            held[index].push((at, formula));
        }
    }
    // A group of one to five blocks, in any order.
    let mut order: Vec<usize> = (0..NAMES.len()).collect();
    for index in (1..order.len()).rev() {
        order.swap(index, random.below(index as u64 + 1) as usize);
    }
    order.truncate(1 + random.below(5) as usize);
    let names: Vec<String> = order.iter().map(|&index| format!("{}X", NAMES[index])).collect();
    let copies: Vec<(BlockId, &str)> = order
        .iter()
        .zip(&names)
        .map(|(&index, name)| (blocks[index], name.as_str()))
        .collect();
    let before: Vec<Vec<String>> = held
        .iter()
        .map(|places| places.iter().map(|(at, _)| text(&mut page, at)).collect())
        .collect();
    let start = fingerprint(page.engine.document_mut());
    let changes = page.apply(vec![group(&copies)]);
    let ids: Vec<BlockId> = changes
        .made
        .iter()
        .map(|made| match made {
            Made::Block(id) => *id,
            other => panic!("seed {seed}: made {other:?}"),
        })
        .collect();
    assert_eq!(ids.len(), order.len(), "seed {seed}");
    for (&index, &copy) in order.iter().zip(&ids) {
        for ((at, _), was) in held[index].iter().zip(&before[index]) {
            let there = Address {
                root: Root::Block(copy),
                path: at.path.clone(),
            };
            assert_eq!(text(&mut page, &there), expected(was, &order), "seed {seed}: {there:?}");
        }
    }
    // The originals read as they did.
    for (places, texts) in held.iter().zip(&before) {
        for ((at, _), was) in places.iter().zip(texts) {
            assert_eq!(&text(&mut page, at), was, "seed {seed}: {at:?}");
        }
    }
    same_as_fresh(&mut page);
    // One undo step back to the start, and redo to the same document.
    let after = fingerprint(page.engine.document_mut());
    assert!(matches!(
        page.send(Request::Undo(changes.record.clone())),
        Reply::Undo(Ok(_))
    ));
    assert_eq!(fingerprint(page.engine.document_mut()), start, "seed {seed}");
    assert!(matches!(page.send(Request::Redo(changes.record)), Reply::Redo(Ok(_))));
    assert_eq!(fingerprint(page.engine.document_mut()), after, "seed {seed}");
}

#[test]
fn r203_random_groups_point_every_inside_reference_at_its_copy() {
    let seeds = std::env::var("GRID_COPY_SEEDS")
        .ok()
        .and_then(|text| text.parse().ok())
        .unwrap_or(200);
    for seed in 1..=seeds {
        fuzz_one(seed);
    }
}

//! R203: `copy_blocks`, several blocks duplicated in one step.

use crate::address::Address;
use crate::case::fold;
use crate::copy_block::rename;
use crate::document::{BlockId, Document};
use crate::error::EngineError;
use crate::names::{Owner, check_block_name};
use crate::object::Object;
use crate::slot::{Slot, check_nested};
use crate::transaction::BlockCopy;

impl Document {
    /// R203: adds a copy of each listed block, named and placed as given,
    /// and answers the copies' ids in the order listed. Each copy is made as
    /// `copy_block` makes one (R138), and a reference inside a copy that
    /// names any copied block points at that block's copy. Nothing is copied
    /// unless every one can be.
    pub(crate) fn copy_blocks(&mut self, copies: Vec<BlockCopy>) -> Result<Vec<BlockId>, EngineError> {
        let mut names: Vec<String> = Vec::with_capacity(copies.len());
        for (index, copy) in copies.iter().enumerate() {
            if !self.blocks.contains_key(&copy.block) {
                return Err(EngineError::MissingBlock);
            }
            if copies[..index].iter().any(|earlier| earlier.block == copy.block) {
                return Err(EngineError::InvalidReference);
            }
            check_block_name(&copy.name)?;
            let folded = fold(&copy.name);
            if self.namespace.owner(&copy.name).is_some() || names.contains(&folded) {
                return Err(EngineError::NameTaken);
            }
            names.push(folded);
        }
        let mut layouts = Vec::with_capacity(copies.len());
        for copy in &copies {
            let layout = Slot::new(copy.layout.clone());
            self.check_pointers(&layout)?;
            check_nested(&layout)?;
            layouts.push(layout);
        }
        // Each Grid's formulas as they read now, as `copy_block` takes them.
        let mut objects = Vec::with_capacity(copies.len());
        for copy in &copies {
            self.settle_grid(copy.block);
            objects.push(self.blocks[&copy.block].object().clone());
        }
        // The copies' ids are the next ones; nothing else takes one between.
        let links: Vec<(BlockId, BlockId)> = copies
            .iter()
            .map(|copy| (copy.block, self.add_block_holding(Object::new())))
            .collect();
        let mut done = Ok(());
        for (((copy, mut object), layout), &(_, to)) in copies.iter().zip(objects).zip(layouts).zip(&links) {
            self.relink_object(&mut object, &links);
            done = rename(&mut object, &copy.name, layout)
                .and_then(|()| self.namespace.claim(&copy.name, Owner::Block(to)))
                .and_then(|()| self.block_object_mut(to).map(|held| *held = object));
            if done.is_err() {
                break;
            }
        }
        if let Err(error) = done {
            // Nothing is journaled yet: the blocks go as they came.
            for (copy, (_, to)) in copies.iter().zip(&links) {
                if self.namespace.owner(&copy.name) == Some(Owner::Block(*to)) {
                    self.namespace.release(&copy.name);
                }
                self.blocks.remove(to);
            }
            return Err(error);
        }
        // R80: the copies' formulas are filed, once every copy is whole.
        for (_, to) in &links {
            self.edited(&Address::block(*to));
        }
        Ok(links.into_iter().map(|(_, to)| to).collect())
    }
}

impl Document {
    /// R203 in a transaction: the copies, each in the change record as a
    /// block made, before the changes the copies set off.
    pub(crate) fn copy_blocks_tracked(&mut self, copies: Vec<BlockCopy>) -> Result<Vec<BlockId>, EngineError> {
        let names: Vec<String> = copies.iter().map(|copy| copy.name.clone()).collect();
        let ids = self.tracked_adds(|doc| doc.copy_blocks(copies))?;
        // After the copies are recorded, so undo finds them as made.
        for name in &names {
            self.bind_name(name);
        }
        Ok(ids)
    }
}

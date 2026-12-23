//! R159: `rename_property` renames a key where it stands. The
//! slot keeps its place in its Object's order (R27), and every formula,
//! Name, validation rule and comment that points at it, or inside it,
//! follows the new name, so nothing that read it turns `#REF!`.

use crate::address::{Address, KeyId, Reference, Root, Step};
use crate::case::same;
use crate::comments::CommentId;
use crate::document::{DATA, Document, LAYOUT, LOCKED, NAME, RETURN};
use crate::error::EngineError;
use crate::formula::{FormulaRef, Node, RefStep};
use crate::names::{NameId, Named, check_key};
use crate::read::{Context, Place};
use crate::slot::Slot;
use crate::value::{Literal, Value};

/// The keys a block holds that the engine itself reads: they keep their
/// names, and no key can take one.
const OWN_KEYS: [&str; 5] = [DATA, NAME, LAYOUT, RETURN, LOCKED];

/// One rename: the key's address before and after.
struct Rename {
    old: Address,
    new: Address,
}

impl Rename {
    /// Where `address` is once the key is renamed, if it is the key or
    /// inside it.
    fn moved(&self, address: &Address) -> Option<Address> {
        if address.root != self.old.root || !address.path.starts_with(&self.old.path) {
            return None;
        }
        let mut path = self.new.path.clone();
        path.extend_from_slice(&address.path[self.old.path.len()..]);
        Some(Address {
            root: address.root,
            path,
        })
    }

    fn old_key(&self) -> KeyId {
        match self.old.path.last() {
            Some(Step::Key(key)) => *key,
            _ => unreachable!("a rename ends in a key"),
        }
    }

    fn new_key(&self) -> KeyId {
        match self.new.path.last() {
            Some(Step::Key(key)) => *key,
            _ => unreachable!("a rename ends in a key"),
        }
    }
}

impl Document {
    /// R159: renames the key at `at` to `name`, in place.
    pub(crate) fn rename_property(&mut self, at: &Address, name: &str) -> Result<(), EngineError> {
        crate::new_ids::outside(at)?;
        let Some((Step::Key(_), parent)) = at.path.split_last() else {
            return Err(EngineError::InvalidReference);
        };
        let Some(slot) = self.peek(at) else {
            self.reach(at)?;
            return Err(EngineError::MissingProperty);
        };
        check_key(name)?;
        let (index, spelling) = self.key_place(at).ok_or(EngineError::InvalidReference)?;
        let block_root = matches!(at.root, Root::Block(_)) && parent.is_empty();
        if block_root && OWN_KEYS.iter().any(|own| same(own, &spelling) || same(own, name)) {
            return Err(EngineError::InvalidName);
        }
        let new = Address {
            root: at.root,
            path: parent.to_vec(),
        }
        .then(Step::Key(self.keys.intern(name)));
        if same(&spelling, name) {
            // Only the spelling changes: the key, and so every reference,
            // stays the same (R27).
            return self.put_renamed(at, &new, &slot, index, name);
        }
        if self.peek(&new).is_some() {
            return Err(EngineError::NameTaken);
        }
        let rename = Rename {
            old: at.clone(),
            new: new.clone(),
        };
        // Everything that follows, worked out before anything changes.
        let readers = self.renamed_readers(&rename)?;
        let names = self.renamed_names(&rename);
        let comments: Vec<(CommentId, Reference)> = self
            .comments
            .iter()
            .filter_map(|(&id, comment)| {
                let target = rename.moved(&comment.anchor.target)?;
                Some((
                    id,
                    Reference {
                        target,
                        ..comment.anchor.clone()
                    },
                ))
            })
            .collect();
        let returned = match at.root {
            Root::Block(block) if block_root => self.names_old_key(block, &spelling),
            _ => None,
        };
        let (split, rechecked) = self.rename_rules(&rename)?;
        // Now everything changes, each change in the record (R101).
        self.put_renamed(at, &new, &slot, index, name)?;
        for (reader, node) in readers {
            let formula = self.intern(node);
            self.replace_formula(&reader, formula)?;
        }
        if !names.is_empty() {
            // Readers are filed through a Name's content, so the graph is
            // filed again on the next recalculation.
            self.invalidate();
        }
        for (id, reference) in names {
            self.tracked_named(id, |doc| {
                if let Some(item) = doc.names.get_mut(&id) {
                    item.content = Named::Reference(reference);
                }
                Ok(())
            })?;
        }
        for (id, anchor) in comments {
            self.tracked_comment(id, |doc| {
                if let Some(comment) = doc.comments.get_mut(&id) {
                    comment.anchor = anchor;
                }
                Ok(())
            })?;
        }
        if let Some(at) = returned {
            self.tracked(&at, |doc| doc.set_slot(&at, Slot::new(Value::text(name))).map(|_| ()))?;
        }
        self.place_rules(split)?;
        self.recheck_rules(rechecked);
        Ok(())
    }

    /// Takes the slot out from under its old key and puts it back under the
    /// new one, at the same place in the order.
    fn put_renamed(
        &mut self,
        old: &Address,
        new: &Address,
        slot: &Slot,
        index: usize,
        name: &str,
    ) -> Result<(), EngineError> {
        self.tracked(old, |doc| doc.remove_slot(old))?;
        let place = (index, crate::shared::Text::from(name));
        self.tracked(new, |doc| doc.put(new, Some(slot), Some(&place)))
    }

    /// The block's `_return` when it names the key being renamed (R156): it
    /// names the new one after.
    fn names_old_key(&mut self, block: crate::document::BlockId, spelling: &str) -> Option<Address> {
        let object = self.blocks.get(&block)?.object();
        match object.get(RETURN).and_then(Slot::value) {
            Some(Value::Literal(Literal::Text(text))) if same(text, spelling) => {
                Some(Address::block(block).then(Step::Key(self.keys.intern(RETURN))))
            }
            _ => None,
        }
    }

    /// Every formula that names the key, with its new tree, at the address
    /// it has once the key is renamed.
    fn renamed_readers(&mut self, rename: &Rename) -> Result<Vec<(Address, Node)>, EngineError> {
        let mut out = Vec::new();
        let mut readers = self.formula_slots();
        readers.extend(self.rowless_fields());
        for reader in readers {
            let Some(formula) = self.formula_to_rewrite(&reader) else {
                continue;
            };
            // R239: a calculated field has one formula for every row, so it
            // doesn't follow a key renamed inside one row's cell.
            let calculated = self.field_formula_over(&reader).is_some();
            let one_row = |reference: &FormulaRef| {
                let same_row = |step: &RefStep| {
                    matches!(
                        step,
                        RefStep::Here(_) | RefStep::HereName(_) | RefStep::Neighbour(..) | RefStep::NeighbourName(..)
                    )
                };
                calculated && reference.path.iter().any(same_row)
            };
            let mut change = |reference: &FormulaRef| {
                if one_row(reference) {
                    return Ok(None);
                }
                Ok(self.renamed_reference(rename, reference, &reader))
            };
            if let Some(node) = formula.tree().map_references(&mut change)? {
                out.push((rename.moved(&reader).unwrap_or(reader), node));
            }
        }
        Ok(out)
    }

    /// The reference with the key's new name, when it steps through the key
    /// by name. A reference that reaches it through a Name or `_return`
    /// holds no step to change.
    fn renamed_reference(&self, rename: &Rename, reference: &FormulaRef, at: &Address) -> Option<FormulaRef> {
        let old = rename.old_key();
        if !reference.path.contains(&RefStep::Key(old)) {
            return None;
        }
        let address = match self.place(reference, Context::of(at)) {
            Place::Slot(address)
            | Place::Range(address, ..)
            | Place::Untyped(address, ..)
            | Place::Spilled(address) => address,
            Place::Gone(_) | Place::Vacant { .. } => return None,
        };
        if address.root != rename.old.root || !address.path.starts_with(&rename.old.path) {
            return None;
        }
        // The reference's steps are the end of the address's path.
        let tail = address.path.len().checked_sub(reference.path.len())?;
        let step = (rename.old.path.len() - 1).checked_sub(tail)?;
        if reference.path.get(step) != Some(&RefStep::Key(old)) {
            return None;
        }
        let mut renamed = reference.clone();
        renamed.path[step] = RefStep::Key(rename.new_key());
        Some(renamed)
    }

    /// Every Name holding a reference to the key or inside it.
    fn renamed_names(&self, rename: &Rename) -> Vec<(NameId, Reference)> {
        self.names
            .iter()
            .filter_map(|(&id, item)| match &item.content {
                Named::Reference(reference) => Some((
                    id,
                    Reference {
                        target: rename.moved(&reference.target)?,
                        ..reference.clone()
                    },
                )),
                Named::Value(_) => None,
            })
            .collect()
    }

    /// Validation rules that read the key follow it (R152). A rule held
    /// inside the renamed slot is found at its new place.
    fn rename_rules(
        &mut self,
        rename: &Rename,
    ) -> Result<(crate::rule_shift::RuleSplit, Vec<crate::rule_shift::RuleHolder>), EngineError> {
        use crate::rule_shift::RuleHolder;
        self.regroup_rules(|doc, holder, original| {
            let (at, moved) = match holder {
                RuleHolder::Slot(at) => (at.clone(), rename.moved(at).map(RuleHolder::Slot)),
                RuleHolder::Line(at, axis, line) => (
                    at.clone(),
                    rename.moved(at).map(|new| RuleHolder::Line(new, *axis, *line)),
                ),
                RuleHolder::Field(at, field) => {
                    (at.clone(), rename.moved(at).map(|new| RuleHolder::Field(new, *field)))
                }
            };
            // Each reference's new form, worked out first: the rewrite
            // itself needs the document mutably.
            let mut formulas = Vec::new();
            crate::check::formulas_in(original, &mut formulas);
            let pairs: Vec<(FormulaRef, FormulaRef)> = formulas
                .iter()
                .flat_map(|formula| formula.tree().references().into_iter().cloned().collect::<Vec<_>>())
                .filter_map(|reference| {
                    let renamed = doc.renamed_reference(rename, &reference, &at)?;
                    Some((reference, renamed))
                })
                .collect();
            let mut change = |reference: &FormulaRef| {
                Ok(pairs
                    .iter()
                    .find(|(before, _)| before == reference)
                    .map(|(_, after)| after.clone()))
            };
            let object = doc.rewrite_object(original, &mut change)?;
            if object.is_none() && moved.is_none() {
                return Ok(None);
            }
            Ok(Some((
                moved.unwrap_or_else(|| holder.clone()),
                object.unwrap_or_else(|| original.clone()),
            )))
        })
    }
}

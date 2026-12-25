//! R10–R16: the document and its blocks.

pub(crate) mod comments;
pub(crate) mod content;
pub(crate) mod copy;
pub(crate) mod copy_block;
pub(crate) mod copy_blocks;
pub(crate) mod edits;
pub(crate) mod error;
pub(crate) mod field_formulas;
pub(crate) mod fill;
pub(crate) mod fill_series;
pub(crate) mod fill_text;
pub(crate) mod filters;
pub(crate) mod in_use;
pub(crate) mod kinds;
pub(crate) mod limits;
pub(crate) mod locks;
pub(crate) mod move_cells;
pub(crate) mod move_rules;
pub(crate) mod named_styles;
pub(crate) mod names;
pub(crate) mod new_ids;
pub(crate) mod new_ids_in_values;
pub(crate) mod operate;
pub(crate) mod record;
pub(crate) mod rename_property;
pub(crate) mod replay;
pub(crate) mod settings;
pub(crate) mod sort;
pub(crate) mod table_rows;
#[cfg(feature = "bench")]
pub(crate) mod table_rows_bench;
pub(crate) mod transaction;

use std::collections::BTreeMap;

use crate::address::{Address, Keys, Reference};
use crate::comments::{Comment, CommentId};
use crate::error::EngineError;
use crate::formulas::Trees;
use crate::names::{NameId, Named, NamedItem, Namespace, Owner, check_block_name, check_name};
use crate::object::{Object, same_key};
use crate::shared::Text;
use crate::slot::{Slot, StyleId, ValidationId, check_depth, check_nested};
use crate::styles::{LookParts, Styles, format_sections};
use crate::validations::Validations;
use crate::value::{Literal, Value};

/// A block's stable id (R10, R11). It never changes, whatever the block is
/// called. Ids are counted per document and never reused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BlockId(pub u64);

/// A sheet's stable id (R10). Never reused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SheetId(pub u32);

#[derive(Clone, Debug)]
pub struct Sheet {
    pub id: SheetId,
    pub name: Text,
    /// R217: taken out of the app's tab strip. The engine reads it nowhere.
    pub hidden: bool,
    /// R217: the tab's colour as the app writes it, or none.
    pub color: Option<Text>,
    /// R222: locked by the workbook's owner.
    pub locked: bool,
}

/// The property that holds a block's Grid (R21).
pub(crate) const DATA: &str = "data";

/// The property that holds a block's position, size and sheet (R15).
pub(crate) const LAYOUT: &str = "_layout";

/// The property that holds a block's name, as text (R11).
pub(crate) const NAME: &str = "_name";

/// The property that names what a bare reference to the block reads (R156).
pub(crate) const RETURN: &str = "_return";

/// The property that locks a block while it holds TRUE (R221).
pub(crate) const LOCKED: &str = "_locked";
/// The hidden property that lists the block's input fields (R243).
pub(crate) const INPUTS: &str = "_inputs";
/// R244: the formulas an input field may be typed over and given back.
pub(crate) const DEFAULTS: &str = "_defaults";

/// A block is an Object (R11). It is the only Object whose `data` property can
/// hold a Grid (R21), and it is the first level of nesting (R90). Properties
/// starting with `_` are stored and read like any other (R14).
#[derive(Clone, Debug)]
pub struct Block {
    object: Object,
}

impl Block {
    /// A block holding this Object, for a sealed record put back (step 7).
    pub(crate) fn from_object(object: Object) -> Block {
        Block { object }
    }

    pub fn object(&self) -> &Object {
        &self.object
    }

    pub fn get(&self, key: &str) -> Option<&Slot> {
        self.object.get(key)
    }
}

/// One document (R10). It holds no global state (R131): two documents never
/// share anything but immutable values.
#[derive(Clone, Debug, Default)]
pub struct Document {
    pub(crate) blocks: BTreeMap<BlockId, Block>,
    next_block: u64,
    pub(crate) sheets: Vec<Sheet>,
    next_sheet: u32,
    /// The one namespace for block names, table names and named items (R12).
    pub(crate) namespace: Namespace,
    /// Named items by stable id (R50).
    pub(crate) names: BTreeMap<NameId, NamedItem>,
    next_name: u32,
    /// Interned Object keys, the ids in property paths (R40).
    pub(crate) keys: Keys,
    /// The shared style dictionary (R60).
    pub(crate) styles: Styles,
    /// The shared validation table (R65).
    pub(crate) validations: Validations,
    /// Comments by stable id (R67).
    pub(crate) comments: BTreeMap<CommentId, Comment>,
    pub(crate) next_comment: u32,
    /// Compiled formula trees, each kept once (R56).
    pub(crate) trees: Trees,
    /// Names formulas hold unresolved, case-folded (R55). A name taken
    /// from this set binds those references.
    pub(crate) unresolved: std::collections::BTreeSet<String>,
    /// Everything calculated: the graph, results, spills and validation
    /// answers, in memory only (R33, R80, R82).
    pub(crate) calc: crate::calc::Calc,
    /// While a transaction runs: every stored change, in order, for its
    /// change record (R101). `None` otherwise. Never kept after (R103).
    pub(crate) journal: Option<Vec<crate::record::Entry>>,
    /// Whether a block Grid may have line shifts waiting (`grid_lag.rs`):
    /// when not, a formula read skips looking. Set by every waiting shift,
    /// cleared before a recalculation that finds none.
    pub(crate) lagging: bool,
    /// R225: named styles by stable id, removed ones too.
    pub(crate) named_styles: BTreeMap<crate::styles::NamedStyleId, crate::named_styles::NamedStyle>,
    /// The last named style id given.
    pub(crate) next_named_style: u32,
    /// R224: the workbook's settings, which the engine reads nowhere.
    pub(crate) settings: Object,
    /// R221: who is asking, for locks. A setting of the session: never in a
    /// record or the file.
    pub(crate) access: crate::locks::Access,
    /// Tests only: line shifts rewrite every moved formula at once, as before
    /// `grid_lag.rs`, to compare against (`tests/lazy_fuzz.rs`).
    #[cfg(test)]
    pub(crate) eager_lines: bool,
}

impl Document {
    /// An empty document.
    pub fn new() -> Document {
        Document::default()
    }

    /// Adds an empty block and returns its id.
    pub(crate) fn add_block(&mut self) -> BlockId {
        self.add_block_holding(Object::new())
    }

    /// Adds a block holding `object` and returns its id. Its name, if it has
    /// one, is the caller's to claim (`copy_block.rs`).
    pub(crate) fn add_block_holding(&mut self, object: Object) -> BlockId {
        let id = BlockId(self.next_block);
        self.next_block += 1;
        self.blocks.insert(id, Block { object });
        // A named reference may point at this id before the block exists
        // (R50); its readers had nothing to file, so the graph is filed
        // again on the next recalculation.
        let awaited = self.names.values().any(|item| {
            matches!(&item.content, Named::Reference(reference) if reference.target.root == crate::address::Root::Block(id))
        });
        if awaited {
            self.invalidate();
        }
        id
    }

    /// Every id counter and table size, for a refused transaction to put
    /// back (R100): blocks; sheets, named items and comments; the style
    /// dictionary's tables; validations.
    pub(crate) fn counters(&self) -> (u64, [u32; 4], [usize; 7], usize) {
        (
            self.next_block,
            [
                self.next_sheet,
                self.next_name,
                self.next_comment,
                self.next_named_style,
            ],
            self.styles.marks(),
            self.validations.seats(),
        )
    }

    /// R194: the next unused id of blocks, named items, sheets, comments,
    /// looks and validation objects, as the file's `DOCU` holds them.
    pub(crate) fn next_ids(&self) -> [u64; 6] {
        [
            self.next_block,
            self.next_name.into(),
            self.next_sheet.into(),
            u64::from(self.next_comment) + 1,
            self.styles.seats() as u64 + 1,
            self.validations.seats() as u64 + 1,
        ]
    }

    /// R199: the next id a block, named item or sheet added now gets, or
    /// the last comment id given, for a document a file builds.
    pub(crate) fn set_next_ids(&mut self, block: u64, name: u32, sheet: u32, last_comment: u32) {
        self.next_block = block;
        self.next_name = name;
        self.next_sheet = sheet;
        self.next_comment = last_comment;
    }

    /// Puts the counters back, and forgets what the tables stored since.
    pub(crate) fn reset_counters(&mut self, counters: (u64, [u32; 4], [usize; 7], usize)) {
        let (block, [sheet, name, comment, named_style], styles, validations) = counters;
        self.next_named_style = named_style;
        self.next_block = block;
        self.next_sheet = sheet;
        self.next_name = name;
        self.next_comment = comment;
        self.styles.truncate(styles);
        self.validations.truncate(validations);
    }

    /// A block by its id.
    pub fn block(&self, id: BlockId) -> Option<&Block> {
        self.blocks.get(&id)
    }

    /// Every block, with its id.
    pub fn blocks(&self) -> impl Iterator<Item = (BlockId, &Block)> {
        self.blocks.iter().map(|(&id, block)| (id, block))
    }

    /// The block's name, read from its `_name` property (R11).
    pub fn block_name(&self, id: BlockId) -> Option<&str> {
        match self.blocks.get(&id)?.get(NAME)?.value()? {
            Value::Literal(Literal::Text(name)) => Some(name),
            _ => None,
        }
    }

    /// A named item (R50).
    pub fn named_item(&self, id: NameId) -> Option<&NamedItem> {
        self.names.get(&id)
    }

    /// The document's key table (R40).
    pub fn keys(&self) -> &Keys {
        &self.keys
    }

    /// The workbook-wide names: blocks and named items.
    pub fn namespace(&self) -> &Namespace {
        &self.namespace
    }

    /// The sheets, in tab order.
    pub fn sheets(&self) -> &[Sheet] {
        &self.sheets
    }

    pub(crate) fn sheet_named(&self, name: &str) -> Option<SheetId> {
        self.sheets
            .iter()
            .find(|sheet| same_key(&sheet.name, name))
            .map(|sheet| sheet.id)
    }

    /// R10: unique among sheets without case (`name_taken`), not empty and no
    /// space at the start or end (`invalid_name`).
    fn check_sheet_name(&self, name: &str, except: Option<SheetId>) -> Result<(), EngineError> {
        check_name(name)?;
        match self.sheet_named(name) {
            Some(id) if Some(id) != except => Err(EngineError::NameTaken),
            _ => Ok(()),
        }
    }

    /// The shared style dictionary (R60).
    pub fn styles(&self) -> &Styles {
        &self.styles
    }

    /// The shared validation table (R65).
    pub fn validations(&self) -> &Validations {
        &self.validations
    }
}

/// Changes, crate-only: the outside world goes through `Document::apply` (step 8).
impl Document {
    /// Removes a block with everything in it, and frees its name.
    pub(crate) fn remove_block(&mut self, id: BlockId) -> Result<Block, EngineError> {
        if let Some(name) = self.block_name(id).map(String::from) {
            self.namespace.release(&name);
        }
        self.settle_grid(id);
        self.drop_readers_within(&Address::block(id));
        let block = self.blocks.remove(&id).ok_or(EngineError::MissingBlock)?;
        self.edited(&Address::block(id));
        Ok(block)
    }

    /// Sets one property of a block and hands back the old record (R31). Only
    /// `data` can hold a Grid (R21). Moving a block is setting `_layout` (R15).
    /// Setting `_name` names the block, with every check of `set_block_name`.
    pub(crate) fn set_property(&mut self, id: BlockId, key: &str, slot: Slot) -> Result<Option<Slot>, EngineError> {
        if !self.blocks.contains_key(&id) {
            return Err(EngineError::MissingBlock);
        }
        if key == DATA {
            self.settle_grid(id);
        }
        // R60, R65: every style and validation id inside points at something.
        self.check_pointers(&slot)?;
        if same_key(key, NAME) {
            let Some(Value::Literal(Literal::Text(name))) = slot.value() else {
                return Err(EngineError::InvalidBlockName);
            };
            let name = name.clone();
            return self.name_block(id, key, &name, slot);
        }
        if same_key(key, DATA) && slot.holds_grid() {
            check_depth(&slot)?;
        } else {
            check_nested(&slot)?;
        }
        let old = self.block_mut(id)?.object.insert(key, slot)?;
        self.edited_property(id, key);
        Ok(old)
    }

    /// R80: tells the calculation a block property changed.
    fn edited_property(&mut self, id: BlockId, key: &str) {
        if self.calc.built {
            let key = self.keys.intern(key);
            self.edited(&Address::block(id).then(crate::address::Step::Key(key)));
        }
    }

    /// Names or renames a block (R11, R12, R13): sets `_name` to the text. The
    /// id never changes.
    pub(crate) fn set_block_name(&mut self, id: BlockId, name: &str) -> Result<(), EngineError> {
        if !self.blocks.contains_key(&id) {
            return Err(EngineError::MissingBlock);
        }
        // Write to the block's own spelling of `_name`, if it has one (R27).
        let key = self.blocks[&id]
            .object
            .keys()
            .find(|key| same_key(key, NAME))
            .unwrap_or(NAME)
            .to_string();
        self.name_block(id, &key, name, Slot::new(Value::text(name)))?;
        Ok(())
    }

    /// Checks the name (R13), moves the block's claim in the namespace (R12) and
    /// stores the slot under `_name` (R11). A refused name changes nothing.
    fn name_block(&mut self, id: BlockId, key: &str, name: &str, slot: Slot) -> Result<Option<Slot>, EngineError> {
        check_block_name(name)?;
        let owner = Owner::Block(id);
        if self.namespace.owner(name).is_some_and(|holder| holder != owner) {
            return Err(EngineError::NameTaken);
        }
        let old_name = self.block_name(id).map(String::from);
        let old = self.block_mut(id)?.object.insert(key, slot)?;
        if let Some(old_name) = old_name {
            self.namespace.release(&old_name);
        }
        self.namespace.claim(name, owner)?;
        self.edited_property(id, key);
        self.bind_name(name);
        Ok(old)
    }

    pub(crate) fn block_object_mut(&mut self, id: BlockId) -> Result<&mut Object, EngineError> {
        Ok(&mut self.block_mut(id)?.object)
    }

    fn block_mut(&mut self, id: BlockId) -> Result<&mut Block, EngineError> {
        self.blocks.get_mut(&id).ok_or(EngineError::MissingBlock)
    }

    /// Adds a named item holding a value of its own (R50). Its name follows R13
    /// and takes its place in the namespace (R12). A Grid is refused (R21, R50).
    /// No block holds the value, so it is the first level (R90); every value
    /// is already inside the limit, because each container checks its own.
    pub(crate) fn add_named_item(&mut self, name: &str, slot: Slot) -> Result<NameId, EngineError> {
        if slot.holds_grid() {
            return Err(EngineError::GridNotAllowed);
        }
        self.check_pointers(&slot)?;
        self.add_named(name, Named::Value(slot))
    }

    /// Adds a named item holding a reference: one slot address for now (R50).
    /// The address is stored as it is, even when nothing is there; reading it
    /// then gives `#REF!` (R57).
    pub(crate) fn add_named_reference(&mut self, name: &str, target: Address) -> Result<NameId, EngineError> {
        self.add_named(name, Named::Reference(Reference::new(target)))
    }

    /// Adds a named item holding a range (R50): `target` leads to the
    /// Grid, List, Array or Table, and `range` says which part of it. Its
    /// positions are all fixed: a relative part is refused with
    /// `invalid_reference`. It is stored as it is, like any reference.
    pub(crate) fn add_named_range(
        &mut self,
        name: &str,
        target: Address,
        range: crate::formula::RangePart,
    ) -> Result<NameId, EngineError> {
        if !crate::shift::fixed(&range) || !crate::shift::ordered(&range) {
            return Err(EngineError::InvalidReference);
        }
        let reference = Reference {
            target,
            range: Some(range),
            deleted: false,
        };
        self.add_named(name, Named::Reference(reference))
    }

    fn add_named(&mut self, name: &str, content: Named) -> Result<NameId, EngineError> {
        check_block_name(name)?;
        let id = NameId(self.next_name);
        self.namespace.claim(name, Owner::Name(id))?;
        self.next_name += 1;
        self.names.insert(
            id,
            NamedItem {
                name: Text::from(name),
                content,
            },
        );
        self.edited(&Address::name(id));
        self.bind_name(name);
        Ok(id)
    }

    /// Renames a named item. Its id stays, so every address to it stays (R50).
    pub(crate) fn rename_named_item(&mut self, id: NameId, name: &str) -> Result<(), EngineError> {
        let Some(old) = self.names.get(&id).map(|item| item.name.clone()) else {
            return Err(EngineError::MissingBlock);
        };
        check_block_name(name)?;
        let owner = Owner::Name(id);
        if self.namespace.owner(name).is_some_and(|holder| holder != owner) {
            return Err(EngineError::NameTaken);
        }
        self.namespace.release(&old);
        self.namespace.claim(name, owner)?;
        if let Some(item) = self.names.get_mut(&id) {
            item.name = Text::from(name);
        }
        self.bind_name(name);
        self.name_spelling_changed(id);
        Ok(())
    }

    /// Removes a named item and frees its name. Its id is never reused (R11).
    pub(crate) fn remove_named_item(&mut self, id: NameId) -> Result<NamedItem, EngineError> {
        let item = self.names.remove(&id).ok_or(EngineError::MissingBlock)?;
        self.namespace.release(&item.name);
        // Readers are filed through the item's content, so the graph is
        // filed again on the next recalculation.
        self.invalidate();
        Ok(item)
    }

    /// Adds a sheet (R10).
    pub(crate) fn add_sheet(&mut self, name: &str) -> Result<SheetId, EngineError> {
        self.check_sheet_name(name, None)?;
        let id = SheetId(self.next_sheet);
        self.next_sheet += 1;
        self.sheets.push(Sheet {
            id,
            name: Text::from(name),
            hidden: false,
            color: None,
            locked: false,
        });
        Ok(id)
    }

    fn sheet_mut(&mut self, id: SheetId) -> Result<&mut Sheet, EngineError> {
        self.sheets
            .iter_mut()
            .find(|sheet| sheet.id == id)
            .ok_or(EngineError::MissingSheet)
    }

    /// R217: hides or shows a sheet. Formulas read a hidden sheet's blocks
    /// as any other's; which sheets may be hidden is the app's rule.
    pub(crate) fn set_sheet_hidden(&mut self, id: SheetId, hidden: bool) -> Result<(), EngineError> {
        self.sheet_mut(id)?.hidden = hidden;
        Ok(())
    }

    /// R222: locks or unlocks a sheet.
    pub(crate) fn set_sheet_locked(&mut self, id: SheetId, locked: bool) -> Result<(), EngineError> {
        self.sheet_mut(id)?.locked = locked;
        Ok(())
    }

    /// R217: sets a sheet's tab colour, or takes it away. Empty text is no
    /// colour.
    pub(crate) fn set_sheet_color(&mut self, id: SheetId, color: Option<&str>) -> Result<(), EngineError> {
        self.sheet_mut(id)?.color = color.filter(|text| !text.is_empty()).map(Text::from);
        Ok(())
    }

    /// R217: moves a sheet to a place in the tab order, counted from 0 among
    /// every sheet, hidden ones too. Answers where it was.
    pub(crate) fn move_sheet(&mut self, id: SheetId, to: usize) -> Result<usize, EngineError> {
        let Some(from) = self.sheets.iter().position(|sheet| sheet.id == id) else {
            return Err(EngineError::MissingSheet);
        };
        if to >= self.sheets.len() {
            return Err(EngineError::OutOfRange);
        }
        let sheet = self.sheets.remove(from);
        self.sheets.insert(to, sheet);
        Ok(from)
    }

    /// Renames a sheet. Its id stays the same.
    pub(crate) fn rename_sheet(&mut self, id: SheetId, name: &str) -> Result<(), EngineError> {
        let Some(position) = self.sheets.iter().position(|sheet| sheet.id == id) else {
            return Err(EngineError::MissingSheet);
        };
        self.check_sheet_name(name, Some(id))?;
        self.sheets[position].name = Text::from(name);
        Ok(())
    }

    /// Removes a sheet (R10). Only its entry goes: the engine doesn't read
    /// `_layout` (R2, R15), so blocks placed on it are the app's to move or
    /// remove in the same transaction (step 8). Its id is never reused.
    pub(crate) fn remove_sheet(&mut self, id: SheetId) -> Result<Sheet, EngineError> {
        let Some(position) = self.sheets.iter().position(|sheet| sheet.id == id) else {
            return Err(EngineError::MissingSheet);
        };
        Ok(self.sheets.remove(position))
    }

    /// Adds a named item holding a value or a reference (R50), by what it
    /// holds.
    pub(crate) fn add_named_content(&mut self, name: &str, content: Named) -> Result<NameId, EngineError> {
        let id = match content {
            Named::Value(slot) => self.add_named_item(name, slot),
            Named::Reference(reference) => match reference.range {
                Some(range) => self.add_named_range(name, reference.target, range),
                None => self.add_named_reference(name, reference.target),
            },
        }?;
        // The formulas waiting for the name are filed through its content:
        // the graph is filed again on the next recalculation.
        self.invalidate();
        Ok(id)
    }

    /// Changes what a named item holds (R50), with the same checks as adding
    /// one. Its id and name stay.
    pub(crate) fn change_named_item(&mut self, id: NameId, content: Named) -> Result<(), EngineError> {
        if !self.names.contains_key(&id) {
            return Err(EngineError::MissingBlock);
        }
        let content = match content {
            Named::Value(slot) => {
                if slot.holds_grid() {
                    return Err(EngineError::GridNotAllowed);
                }
                self.check_pointers(&slot)?;
                Named::Value(slot)
            }
            Named::Reference(reference) => {
                if let Some(range) = &reference.range
                    && (!crate::shift::fixed(range) || !crate::shift::ordered(range))
                {
                    return Err(EngineError::InvalidReference);
                }
                Named::Reference(Reference {
                    target: reference.target,
                    range: reference.range,
                    deleted: false,
                })
            }
        };
        if let Some(item) = self.names.get_mut(&id) {
            item.content = content;
        }
        // Readers are filed through the item's content, so a new content
        // files the graph again on the next recalculation.
        self.invalidate();
        Ok(())
    }

    /// Adds a look to the style dictionary and answers its style id (R60). A
    /// look already there answers its existing id. A look with no parts answers
    /// `invalid_shape`. A number format of the wrong
    /// shape answers `invalid_format` (R61); a part pointing at a style or
    /// validation the document doesn't have answers `missing_style` or
    /// `missing_validation`. A refused look adds nothing.
    pub(crate) fn add_style(&mut self, parts: LookParts) -> Result<StyleId, EngineError> {
        self.check_look(&parts)?;
        Ok(self.styles.add(parts))
    }

    /// `add_style` for a look a file holds: it takes the next id, whether or
    /// not one like it is there (R199).
    pub(crate) fn add_saved_style(&mut self, parts: LookParts) -> Result<StyleId, EngineError> {
        self.check_look(&parts)?;
        Ok(self.styles.add_saved(parts))
    }

    fn check_look(&self, parts: &LookParts) -> Result<(), EngineError> {
        // A look with no parts never gets an id: no style is no id (R60).
        if parts.is_empty() {
            return Err(EngineError::InvalidShape);
        }
        if let Some(code) = &parts.number_format {
            format_sections(code)?;
        }
        // R226: a base the table has, removed or not.
        if parts
            .based_on
            .is_some_and(|base| !self.named_styles.contains_key(&base))
        {
            return Err(EngineError::MissingNamedStyle);
        }
        for (_, part) in parts.objects() {
            if let Some(part) = part {
                self.check_object_pointers(part)?;
            }
        }
        Ok(())
    }

    /// Adds a validation object to the shared table and answers its id (R65).
    /// One already there answers its existing id. Its fields aren't checked
    /// (open question 2).
    pub(crate) fn add_validation(&mut self, object: Object) -> Result<ValidationId, EngineError> {
        self.check_object_pointers(&object)?;
        Ok(self.validations.add(object))
    }
}

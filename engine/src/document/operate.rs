//! R100: applying a transaction, operation by operation, all or nothing.

use crate::address::{Address, Step};
use crate::document::{BlockId, Document, LAYOUT, NAME};
use crate::error::EngineError;
use crate::functions::Functions;
use crate::lines::LineShift;
use crate::list::List;
use crate::record::{Entry, Record};
use crate::shared::Shared;
use crate::slot::{Input, Slot};
use crate::table::Table;
use crate::value::Value;

use crate::transaction::{Applied, Made, Operation, Transaction};

impl Document {
    /// R100: applies a transaction, all or nothing. If an operation fails,
    /// the document is as it was and the answer is that first error (R89).
    /// Then recalculates (R80) and answers the changed list and the change
    /// record (R101, R107).
    pub fn apply(&mut self, transaction: Transaction, functions: &Functions) -> Result<Applied, EngineError> {
        // R186: an edit cancels a paused run first.
        self.cancel_run();
        let context = self.calc.next_context.take();
        let spills = self.calc.spills.clone();
        let counters = self.counters();
        self.journal = Some(Vec::new());
        // What each operation made, by index, for "new #k" (R108).
        let mut by_index = Vec::with_capacity(transaction.operations.len());
        // Every id made, in order: an operation's one, or a group's (R203).
        let mut made = Vec::new();
        let mut failed = None;
        for mut operation in transaction.operations {
            let done = crate::new_ids::resolve(&mut operation, &by_index)
                .and_then(|()| self.compile_texts(&mut operation, functions))
                .and_then(|()| self.operate(operation, functions, &mut made));
            match done {
                Ok(one) => {
                    made.extend(one);
                    by_index.push(one);
                }
                Err(error) => {
                    failed = Some(error);
                    break;
                }
            }
        }
        let entries = self.journal.take().unwrap_or_default();
        if let Some(error) = failed {
            self.roll_back(&entries);
            // Ids and table seats the transaction used are free again: the
            // document is exactly as it was (R100).
            self.reset_counters(counters);
            self.recalc(functions);
            return Err(error);
        }
        self.calc.next_context = context;
        let recalculated = self.recalc(functions);
        let changed = self.changed_list(&entries, &recalculated, &spills);
        Ok(Applied {
            changed,
            record: Record { entries },
            made,
        })
    }

    /// Runs one operation and answers the id it made. An operation that
    /// makes several (R203) lists them in `group` and answers none, so no
    /// "new #k" names it (R108).
    fn operate(
        &mut self,
        operation: Operation,
        functions: &Functions,
        group: &mut Vec<Made>,
    ) -> Result<Option<Made>, EngineError> {
        // Where a value that may hold formulas is stored.
        let stored = match &operation {
            Operation::SetValue { at, .. } | Operation::SetProperty { at, .. } => Some(at.clone()),
            Operation::InsertRows { table, .. } | Operation::InsertItems { list: table, .. } => Some(table.clone()),
            Operation::ChangeName { name, .. } => Some(Address::name(*name)),
            _ => None,
        };
        self.check_locks(&operation)?;
        let made = self.operate_one(operation, functions, group)?;
        let stored = match made {
            Some(Made::Name(id)) => Some(Address::name(id)),
            _ => stored,
        };
        if let Some(at) = stored {
            self.type_inside(&at);
        }
        Ok(made)
    }

    fn operate_one(
        &mut self,
        operation: Operation,
        functions: &Functions,
        group: &mut Vec<Made>,
    ) -> Result<Option<Made>, EngineError> {
        match operation {
            Operation::SetValue { at, value } => self.set_input(&at, Input::Value(value))?,
            Operation::SetFormula { at, text } => {
                let formula = self.compile(&text, &at, functions)?;
                self.set_input(&at, Input::Formula(formula))?;
            }
            Operation::SetProperty { at, slot } => {
                key_last(&at)?;
                self.tracked(&at, |doc| doc.set_slot(&at, slot))?;
            }
            Operation::RemoveProperty { at } => {
                key_last(&at)?;
                if self.peek(&at).is_none() {
                    self.reach(&at)?;
                    return Err(EngineError::MissingProperty);
                }
                self.tracked(&at, |doc| doc.remove_slot(&at))?;
            }
            Operation::SetStyle { at, style } => self.change_record(&at, |slot| slot.style = style)?,
            Operation::SetValidation { at, validation } => {
                self.change_record(&at, |slot| slot.validation = validation)?
            }
            Operation::AddBlock => {
                let id = self.tracked_add(
                    |doc| Ok(doc.add_block()),
                    |doc, id| {
                        Some(Entry::Block {
                            id: *id,
                            before: None,
                            after: doc.blocks.get(id).cloned(),
                        })
                    },
                )?;
                return Ok(Some(Made::Block(id)));
            }
            Operation::CopyBlock { block, name, layout } => {
                let id = self.tracked_add(
                    |doc| doc.copy_block(block, &name, layout),
                    |doc, id| {
                        Some(Entry::Block {
                            id: *id,
                            before: None,
                            after: doc.blocks.get(id).cloned(),
                        })
                    },
                )?;
                // After the copy is recorded, so undo finds it as made.
                self.bind_name(&name);
                return Ok(Some(Made::Block(id)));
            }
            Operation::CopyBlocks { copies } => {
                group.extend(self.copy_blocks_tracked(copies)?.into_iter().map(Made::Block));
            }
            Operation::RenameBlock { block, name } => {
                let at = self.key_address(block, NAME);
                self.tracked(&at, |doc| doc.set_block_name(block, &name))?;
            }
            Operation::MoveBlock { block, layout } => {
                let at = self.key_address(block, LAYOUT);
                self.set_input(&at, Input::Value(layout))?;
            }
            Operation::RemoveBlock { block } => {
                let before = self.blocks.get(&block).cloned();
                self.remove_block(block)?;
                self.journal_push(Entry::Block {
                    id: block,
                    before,
                    after: None,
                });
            }
            Operation::AddName { name, content } => {
                let id = self.tracked_add(
                    |doc| doc.add_named_content(&name, content),
                    |doc, id| {
                        Some(Entry::Named {
                            id: *id,
                            before: None,
                            after: doc.names.get(id).cloned(),
                        })
                    },
                )?;
                return Ok(Some(Made::Name(id)));
            }
            Operation::ChangeName { name, content } => {
                self.tracked_named(name, |doc| doc.change_named_item(name, content))?
            }
            Operation::RenameName { name, to } => self.tracked_named(name, |doc| doc.rename_named_item(name, &to))?,
            Operation::RemoveName { name } => {
                self.tracked_named(name, |doc| doc.remove_named_item(name).map(|_| ()))?
            }
            Operation::AddSheet { name } => {
                let id = self.add_sheet(&name)?;
                let position = self.sheets.len() - 1;
                let after = self.sheets.last().cloned();
                self.journal_push(Entry::Sheet {
                    id,
                    position,
                    before: None,
                    after,
                });
                return Ok(Some(Made::Sheet(id)));
            }
            Operation::RenameSheet { sheet, name } => {
                let position = self.sheets.iter().position(|s| s.id == sheet);
                let before = position.map(|at| self.sheets[at].clone());
                self.rename_sheet(sheet, &name)?;
                let position = position.unwrap_or_default();
                let after = Some(self.sheets[position].clone());
                self.journal_push(Entry::Sheet {
                    id: sheet,
                    position,
                    before,
                    after,
                });
            }
            Operation::SetSheetHidden { sheet, hidden } => {
                self.tracked_sheet(sheet, |doc| doc.set_sheet_hidden(sheet, hidden))?;
            }
            Operation::SetSettings { object } => self.set_settings(object)?,
            Operation::AddNamedStyle { name, look } => {
                let id = self.add_named_style(&name, look)?;
                let after = self.named_styles.get(&id).cloned();
                self.journal_push(Entry::NamedStyle {
                    id,
                    before: None,
                    after,
                });
                return Ok(Some(Made::NamedStyle(id)));
            }
            Operation::SetNamedStyle { style, name, look } => {
                let before = self.named_styles.get(&style).cloned();
                self.set_named_style(style, &name, look)?;
                self.journal_named_style(style, before);
            }
            Operation::RemoveNamedStyle { style } => {
                let before = self.named_styles.get(&style).cloned();
                self.remove_named_style(style)?;
                self.journal_named_style(style, before);
            }
            Operation::SetSheetLocked { sheet, locked } => {
                self.tracked_sheet(sheet, |doc| doc.set_sheet_locked(sheet, locked))?;
            }
            Operation::SetSheetColor { sheet, color } => {
                self.tracked_sheet(sheet, |doc| doc.set_sheet_color(sheet, color.as_deref()))?;
            }
            Operation::MoveSheet { sheet, to } => {
                // Out at its old place, in at the new one: undone in reverse.
                let from = self.move_sheet(sheet, to)?;
                let moved = self.sheets[to].clone();
                self.journal_push(Entry::Sheet {
                    id: sheet,
                    position: from,
                    before: Some(moved.clone()),
                    after: None,
                });
                self.journal_push(Entry::Sheet {
                    id: sheet,
                    position: to,
                    before: None,
                    after: Some(moved),
                });
            }
            Operation::RemoveSheet { sheet } => {
                let position = self.sheets.iter().position(|s| s.id == sheet).unwrap_or_default();
                let before = self.remove_sheet(sheet)?;
                self.journal_push(Entry::Sheet {
                    id: sheet,
                    position,
                    before: Some(before),
                    after: None,
                });
            }
            Operation::AddComment { anchor, message } => {
                let id = self.add_comment(anchor, message)?;
                let after = self.comments.get(&id).cloned();
                self.journal_push(Entry::Comment {
                    id,
                    before: None,
                    after,
                });
                return Ok(Some(Made::Comment(id)));
            }
            Operation::AddMessage { comment, message } => {
                self.tracked_comment(comment, |doc| doc.add_message(comment, message))?
            }
            Operation::RemoveComment { comment } => {
                self.tracked_comment(comment, |doc| doc.remove_comment(comment).map(|_| ()))?
            }
            Operation::SetComment { comment, object } => {
                self.tracked_comment(comment, |doc| doc.set_comment(comment, object))?
            }
            Operation::InsertLines { block, axis, at, count } => {
                self.shift_lines(block, axis, LineShift::Insert { at, count })?;
            }
            Operation::DeleteLines { block, axis, at, count } => {
                self.shift_lines(block, axis, LineShift::Delete { at, count })?;
            }
            Operation::InsertRows { table, at, rows } => self.change_table(&table, |t| {
                for (offset, row) in rows.into_iter().enumerate() {
                    t.insert_row(at + offset, row)?;
                }
                Ok(())
            })?,
            Operation::DeleteRows { table, at, count } => self.change_table(&table, |t| {
                if at.checked_add(count).is_none_or(|end| end > t.row_count()) {
                    return Err(EngineError::OutOfRange);
                }
                for _ in 0..count {
                    t.remove_row(at)?;
                }
                Ok(())
            })?,
            Operation::SortRows {
                table,
                field,
                descending,
            } => {
                let results = self.sort_results(&table, field);
                self.change_table(&table, |t| t.sort_rows(field, descending, &results))?
            }
            Operation::InsertField { table, at, name } => {
                let mut made = None;
                self.change_table(&table, |t| {
                    made = Some(t.insert_field(at, &name)?);
                    Ok(())
                })?;
                return Ok(made.map(Made::Field));
            }
            Operation::DeleteFields { table, fields } => self.change_table(&table, |t| t.delete_fields(&fields))?,
            Operation::RenameField { table, field, name } => {
                self.change_table(&table, |t| t.rename_field(field, &name))?
            }
            Operation::MoveField { table, field, to } => self.change_table(&table, |t| t.move_field(field, to))?,
            Operation::RenameProperty { at, name } => self.rename_property(&at, &name)?,
            Operation::SetFilters { table, filters } => self.change_table(&table, |t| t.set_filters(filters))?,
            Operation::ReorderRows { table, order } => self.change_table(&table, |t| t.reorder_rows(&order))?,
            Operation::InsertItems { list, at, items } => self.change_list(&list, |l| {
                for (offset, item) in items.into_iter().enumerate() {
                    l.insert(at + offset, item)?;
                }
                Ok(())
            })?,
            Operation::DeleteItems { list, at, count } => self.change_list(&list, |l| {
                if at.checked_add(count).is_none_or(|end| end > l.len()) {
                    return Err(EngineError::OutOfRange);
                }
                for _ in 0..count {
                    l.remove(at);
                }
                Ok(())
            })?,
            Operation::CopyCells {
                from,
                rows,
                columns,
                to,
                at,
            } => self.copy_cells(from, rows, columns, to, at)?,
            Operation::Fill {
                block,
                rows,
                columns,
                to,
                count,
                mode,
            } => self.fill(block, rows, columns, to, count, mode)?,
            Operation::MoveCells {
                from,
                rows,
                columns,
                to,
                at,
            } => self.move_cells(from, rows, columns, to, at)?,
            Operation::SetLineStyle { at, axis, line, style } => {
                self.set_line_look(&at, axis, line, false, style.map(|style| style.0))?
            }
            Operation::SetLineSize { at, axis, line, size } => self.set_line_look(&at, axis, line, true, size)?,
            Operation::SetLineValidation {
                at,
                axis,
                line,
                validation,
            } => self.set_line_validation(&at, axis, line, validation)?,
            Operation::AddStyle { look } => {
                let seats = self.styles.seats();
                let id = self.add_style(look)?;
                if self.styles.seats() > seats {
                    let after = self.styles.look(id).copied();
                    self.journal_push(Entry::Look {
                        id,
                        before: None,
                        after,
                    });
                }
                return Ok(Some(Made::Style(id)));
            }
            Operation::AddValidation { object } => {
                let seats = self.validations.seats();
                let id = self.add_validation(object)?;
                if self.validations.seats() > seats {
                    let after = self.validations.get(id).cloned();
                    self.journal_push(Entry::Validation {
                        id,
                        before: None,
                        after,
                    });
                }
                return Ok(Some(Made::Validation(id)));
            }
        }
        Ok(None)
    }

    /// The address of a block's top-level key.
    fn key_address(&mut self, block: BlockId, key: &str) -> Address {
        let key = self.keys.intern(key);
        Address::block(block).then(Step::Key(key))
    }

    /// Sets a slot's input and keeps its style and validation (R31). A slot
    /// not there yet (a blank Grid cell, a new key) starts with neither.
    fn set_input(&mut self, at: &Address, input: Input) -> Result<(), EngineError> {
        self.change_record(at, |slot| slot.input = input)
    }

    pub(crate) fn change_record(&mut self, at: &Address, change: impl FnOnce(&mut Slot)) -> Result<(), EngineError> {
        let mut slot = self.peek(at).unwrap_or_else(Slot::empty);
        change(&mut slot);
        self.tracked(at, |doc| doc.set_slot(at, slot)).map(|_| ())
    }

    /// Changes the Table at `at`: a new Table in the same slot, so the
    /// record holds the Table before and after (R73, R101).
    fn change_table(
        &mut self,
        at: &Address,
        change: impl FnOnce(&mut Table) -> Result<(), EngineError>,
    ) -> Result<(), EngineError> {
        let slot = match self.peek(at) {
            Some(slot) => slot,
            None => {
                self.reach(at)?;
                return Err(EngineError::MissingProperty);
            }
        };
        let Some(Value::Table(table)) = slot.value() else {
            return Err(EngineError::InvalidReference);
        };
        let mut table = (**table).clone();
        change(&mut table)?;
        let slot = Slot {
            input: Input::Value(Value::Table(Shared::new(table))),
            ..slot
        };
        self.tracked(at, |doc| doc.set_slot(at, slot)).map(|_| ())
    }

    /// R150: the results of a Table field's formulas, by row position, as
    /// last calculated: what a sort by the field orders them by. A formula
    /// not yet calculated reads Empty.
    fn sort_results(&self, table: &Address, field: crate::table::FieldId) -> Vec<Value> {
        let rows = match self.peek(table).as_ref().and_then(Slot::value) {
            Some(Value::Table(t)) => t.row_count(),
            _ => 0,
        };
        (0..rows as u32)
            .map(|row| {
                let at = table.clone().then(Step::Field(field, row));
                match self.calc.results.get(&at) {
                    Some(Ok(value)) => value.clone(),
                    Some(Err(_)) => Value::error_at(crate::kinds::ErrorKind::Value, &at),
                    None => Value::Empty,
                }
            })
            .collect()
    }

    /// R26, R44: changes the List at `at` as one value, so the change record
    /// holds it before and after.
    fn change_list(
        &mut self,
        at: &Address,
        change: impl FnOnce(&mut List) -> Result<(), EngineError>,
    ) -> Result<(), EngineError> {
        let slot = match self.peek(at) {
            Some(slot) => slot,
            None => {
                self.reach(at)?;
                return Err(EngineError::MissingProperty);
            }
        };
        let Some(Value::List(list)) = slot.value() else {
            return Err(EngineError::InvalidReference);
        };
        let mut list = (**list).clone();
        change(&mut list)?;
        let slot = Slot {
            input: Input::Value(Value::List(Shared::new(list))),
            ..slot
        };
        self.tracked(at, |doc| doc.set_slot(at, slot)).map(|_| ())
    }
}

/// A property's address ends in a key.
fn key_last(at: &Address) -> Result<(), EngineError> {
    match at.path.last() {
        Some(Step::Key(_)) => Ok(()),
        _ => Err(EngineError::InvalidReference),
    }
}

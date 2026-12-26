//! Rule tests (P3). They live inside the crate because the changes they make
//! are crate-only: the outside world goes through `Document::apply` (step 8).

mod addresses;
mod arithmetic;
mod block_return;
mod calculated_fields;
mod checks;
mod comments;
mod condition_items;
mod copy_block;
mod copy_blocks;
mod copy_cells_undo;
mod copy_containers;
mod criteria_index;
mod cycles;
mod delete_fuzz;
mod document;
mod edits;
mod entry;
mod error_reasons;
mod evaluate_override;
mod field_lists;
mod field_name_spaces;
mod field_ranges;
mod file_format;
mod file_fuzz;
mod file_golden;
mod file_upgrade;
mod fill;
mod fingerprint;
mod formula_aggregates;
mod formula_and;
mod formula_array_math;
mod formula_array_recalc;
mod formula_array_values;
mod formula_arrays;
mod formula_complex;
mod formula_complex_arithmetic;
mod formula_complex_values;
mod formula_conditional_aggregates;
mod formula_conditional_recalc;
mod formula_conditional_values;
mod formula_criteria_masks;
mod formula_database;
mod formula_engineering;
mod formula_error_handlers;
mod formula_error_type;
mod formula_false;
mod formula_finance;
mod formula_if;
mod formula_ifs;
mod formula_isblank;
mod formula_iserr;
mod formula_iserror;
mod formula_iseven;
mod formula_islogical;
mod formula_isna;
mod formula_isnontext;
mod formula_isnumber;
mod formula_isodd;
mod formula_istext;
mod formula_lambda;
mod formula_logic;
mod formula_lookup_recalc;
mod formula_lookup_shapes;
mod formula_lookup_values;
mod formula_lookups;
mod formula_math;
mod formula_math_collections;
mod formula_n_type;
mod formula_na;
mod formula_not;
mod formula_number_collections;
mod formula_number_recalc;
mod formula_number_theory;
mod formula_or;
mod formula_refs;
mod formula_reshape;
mod formula_reshape_recalc;
mod formula_statistics;
mod formula_statistics_aliases;
mod formula_statistics_recalc;
mod formula_statistics_values;
mod formula_switch;
mod formula_trigonometry;
mod formula_true;
mod formulas;
mod graph_fuzz;
mod graph_groups;
mod grids;
mod inspect;
mod inspect_regressions;
mod join_dates;
mod left_out_functions;
mod line_sizes;
mod line_style_answer;
mod line_validations;
mod list_array_windows;
mod list_items;
mod list_literals;
mod locked_defaults;
mod locked_inputs;
mod locks;
mod lookup_functions;
mod lookup_index;
mod lookups;
mod many_keys;
mod move_cells;
mod move_fuzz;
mod moved_marks;
mod named_styles;
mod neighbours;
mod new_ids;
mod number_runs;
mod order_stand_ins;
mod position_kinds;
mod properties_this;
mod qa_decisions;
mod recalc;
mod refused;
mod remove_block_wakes;
mod rename_property;
mod rule_shift;
mod rule_shift_fuzz;
mod same_row;
mod saved_formulas;
mod set_comment;
mod settings;
mod shapes;
mod sheet_state;
mod sibling_reads;
mod slices;
mod slot_flags;
mod slots;
mod sort_formulas;
mod sorting;
mod spill_fuzz;
mod spill_loops;
mod spills;
mod strict_types;
mod styles;
mod table_fields;
mod table_filters;
mod table_rows;
mod tables;
mod timing;
mod undo_fit;
mod undo_fuzz;
mod undo_stack;
mod validation_uses;
mod values;
mod wire;
mod wire_fuzz;

use crate::*;

/// A document whose style dictionary and validation table already hold the
/// first `styles` and `validations` ids, so tests can point slots at them
/// (R60, R65: a dangling id is refused).
pub(crate) fn document_with_ids(styles: u32, validations: u32) -> Document {
    let mut doc = Document::new();
    for n in 0..styles {
        let mut fill = Object::new();
        fill.set("n", Slot::new(Value::number(f64::from(n)))).unwrap();
        let parts = LookParts {
            fill: Some(fill),
            ..LookParts::default()
        };
        assert_eq!(doc.add_style(parts).unwrap(), StyleId(n + 1));
    }
    for n in 0..validations {
        let mut rule = Object::new();
        rule.set("n", Slot::new(Value::number(f64::from(n)))).unwrap();
        assert_eq!(doc.add_validation(rule).unwrap(), ValidationId(n + 1));
    }
    doc
}

/// Display text read back into a slot's address (R41) through the formula
/// reader, the path the Resolve question takes (R112). Text that reads as
/// something other than one slot answers `invalid_reference`, and a name
/// nothing owns `missing_block`.
pub(crate) trait AddressOf {
    fn address(&mut self, text: &str) -> Result<Address, EngineError>;
}

impl AddressOf for Document {
    fn address(&mut self, text: &str) -> Result<Address, EngineError> {
        use crate::read::{Context, Place};
        let formula = self.compile_for_check(&format!("={text}"), &Functions::new(), false)?;
        let mut tree = formula.tree();
        while let Node::Group(inner) = tree {
            tree = inner;
        }
        let Node::Reference(reference) = tree else {
            return Err(EngineError::InvalidReference);
        };
        let at = Address::name(NameId(u32::MAX));
        let ctx = Context {
            at: &at,
            origin: (0, 0),
            own: None,
        };
        let mut place = self.place(reference, ctx);
        if let Place::Untyped(address, steps, range) = place {
            place = self.retype(address, &steps, range);
        }
        match place {
            Place::Slot(address) => Ok(address),
            Place::Gone(ErrorKind::Name) => Err(EngineError::MissingBlock),
            _ => Err(EngineError::InvalidReference),
        }
    }
}

/// Adds a row at the end of a Table, for building test tables.
pub(crate) trait PushRow {
    fn push_row(&mut self, slots: Vec<Slot>) -> Result<(), EngineError>;
}

impl PushRow for Table {
    fn push_row(&mut self, slots: Vec<Slot>) -> Result<(), EngineError> {
        self.insert_row(self.row_count(), slots)
    }
}

/// Removes one property of a block the way `remove_property` does (R31), and
/// hands back the record it held.
pub(crate) trait RemoveProperty {
    fn remove_property(&mut self, id: BlockId, key: &str) -> Result<Option<Slot>, EngineError>;
}

impl RemoveProperty for Document {
    fn remove_property(&mut self, id: BlockId, key: &str) -> Result<Option<Slot>, EngineError> {
        let at = Address::block(id).then(Step::Key(self.keys.intern(key)));
        let old = self.peek(&at);
        self.remove_slot(&at)?;
        Ok(old)
    }
}
mod lazy_fuzz;
mod line_scope;

mod formula_ranked_statistics;

mod formula_ranked_recalc;
mod formula_ranked_values;

mod formula_text;

mod formula_regex;
mod formula_text_iso;
mod formula_text_recalc;
mod formula_text_values;

mod formula_dates;

mod formula_bond_recalc;
mod formula_bond_scaling;
mod formula_bond_values;
mod formula_bonds;
mod formula_date_recalc;
mod formula_date_values;

mod formula_distributions;

mod formula_distribution_names;

mod formula_distribution_review;
mod formula_ets;
mod formula_regression;

mod formula_distribution_limits;

mod formula_f_test_scale;

mod formula_grouping;
mod formula_grouping_modes;
mod formula_grouping_recalc;
mod formula_grouping_speed;

mod clock_runs;
mod formula_clock;
mod formula_parsing;
mod formula_parsing_values;
mod formula_references;
mod reference_closures;
mod reference_recalc;
mod reference_review;

mod formula_total_filters;
mod formula_total_values;
mod formula_totals;
mod reference_sizes;
mod reference_sources;
mod reference_values;
mod text_format;
mod wire_clock;

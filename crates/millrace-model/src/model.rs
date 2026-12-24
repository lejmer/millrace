use std::collections::btree_map::Entry;
use std::error::Error;
use std::fmt;

use millrace_assumption_ir::{
    AssumptionIr, ConstraintUseIr, DuplicateAssumption, DuplicateConstraintUse,
};
use millrace_core::{ColumnId, ExpressionId, InputId, RootId};
use millrace_expression_ir::ExpressionIr;
use millrace_model_ir::{InputIr, ModelIr};
use millrace_symbols::{InputBinding, QuantityType};

/// Rust authoring interface for a model whose references may still be unresolved.
#[derive(Debug, Default)]
pub struct ModelBuilder {
    pub(super) ir: ModelIr,
}

impl ModelBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn as_ir(&self) -> &ModelIr {
        &self.ir
    }

    pub fn into_ir(self) -> ModelIr {
        self.ir
    }

    pub fn declare_assumption(&mut self, premise: AssumptionIr) -> Result<(), DuplicateAssumption> {
        self.ir.assumptions.insert(premise)
    }

    pub fn attach_constraint(
        &mut self,
        usage: ConstraintUseIr,
    ) -> Result<(), DuplicateConstraintUse> {
        self.ir.constraints.insert(usage)
    }

    /// Declare an output together with the observations that drive it.
    pub fn declare_check(
        &mut self,
        root: RootId,
        expression: ExpressionId,
        check: millrace_model_ir::CheckIr,
    ) -> Result<(), DuplicateRoot> {
        self.declare_output(root, expression)?;
        self.ir.checks.insert(root, check);
        Ok(())
    }

    pub fn declare_ledger(
        &mut self,
        ledger: millrace_model_ir::LedgerIr,
    ) -> Result<(), DuplicateLedger> {
        if self.ir.ledger.is_some() {
            return Err(DuplicateLedger);
        }
        self.ir.ledger = Some(ledger);
        Ok(())
    }

    /// Declare a quantity input backed by the column with the same numeric ID.
    pub fn bind_quantity_column(
        &mut self,
        id: InputId,
        quantity: QuantityType,
    ) -> Result<(), DuplicateInput> {
        self.declare_input(
            id,
            InputIr::Direct(InputBinding::column(ColumnId(id.0), quantity)),
        )
    }

    pub fn declare_input(&mut self, id: InputId, input: InputIr) -> Result<(), DuplicateInput> {
        match self.ir.inputs.entry(id) {
            Entry::Vacant(entry) => {
                entry.insert(input);
                Ok(())
            }
            Entry::Occupied(_) => Err(DuplicateInput(id)),
        }
    }

    pub fn define_expression(
        &mut self,
        id: ExpressionId,
        expression: ExpressionIr,
    ) -> Result<(), DuplicateExpression> {
        match self.ir.expressions.entry(id) {
            Entry::Vacant(entry) => {
                entry.insert(expression);
                Ok(())
            }
            Entry::Occupied(_) => Err(DuplicateExpression(id)),
        }
    }

    /// Expose an expression under a distinct output root. Several roots can share it.
    pub fn declare_output(
        &mut self,
        root: RootId,
        expression: ExpressionId,
    ) -> Result<(), DuplicateRoot> {
        match self.ir.roots.entry(root) {
            Entry::Vacant(entry) => {
                entry.insert(expression);
                Ok(())
            }
            Entry::Occupied(_) => Err(DuplicateRoot(root)),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DuplicateInput(pub InputId);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DuplicateLedger;

impl fmt::Display for DuplicateLedger {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("duplicate ledger declaration")
    }
}

impl Error for DuplicateLedger {}

impl fmt::Display for DuplicateInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "duplicate declaration for {:?}", self.0)
    }
}

impl Error for DuplicateInput {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DuplicateRoot(pub RootId);

impl fmt::Display for DuplicateRoot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "duplicate definition for {:?}", self.0)
    }
}

impl Error for DuplicateRoot {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DuplicateExpression(pub ExpressionId);

impl fmt::Display for DuplicateExpression {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "duplicate expression {:?}", self.0)
    }
}

impl Error for DuplicateExpression {}

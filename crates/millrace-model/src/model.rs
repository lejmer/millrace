use std::collections::btree_map::Entry;
use std::error::Error;
use std::fmt;

use millrace_assumption_ir::{Assumption, DuplicateAssumption};
use millrace_core::{ColumnId, ExpressionId, InputId, RootId};
use millrace_expression_ir::Expression;
use millrace_model_ir::{Input, ModelIr};
use millrace_symbols::{Binding, QuantityType};

#[derive(Debug, Default)]
pub struct Model {
    ir: ModelIr,
}

impl Model {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn ir(&self) -> &ModelIr {
        &self.ir
    }

    pub fn into_ir(self) -> ModelIr {
        self.ir
    }

    pub fn assume(&mut self, premise: Assumption) -> Result<(), DuplicateAssumption> {
        self.ir.assumptions.insert(premise)
    }

    pub fn bind(&mut self, id: InputId, quantity: QuantityType) -> Result<(), DuplicateInput> {
        self.declare(id, Input::Direct(Binding::column(ColumnId(id.0), quantity)))
    }

    pub fn declare(&mut self, id: InputId, input: Input) -> Result<(), DuplicateInput> {
        match self.ir.inputs.entry(id) {
            Entry::Vacant(entry) => {
                entry.insert(input);
                Ok(())
            }
            Entry::Occupied(_) => Err(DuplicateInput(id)),
        }
    }

    pub fn define(
        &mut self,
        id: ExpressionId,
        expression: Expression,
    ) -> Result<(), DuplicateExpression> {
        match self.ir.expressions.entry(id) {
            Entry::Vacant(entry) => {
                entry.insert(expression);
                Ok(())
            }
            Entry::Occupied(_) => Err(DuplicateExpression(id)),
        }
    }

    pub fn output(&mut self, root: RootId, expression: ExpressionId) -> Result<(), DuplicateRoot> {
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

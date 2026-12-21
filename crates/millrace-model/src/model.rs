use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::error::Error;
use std::fmt;

use millrace_assumptions::Catalogue;
use millrace_core::{AssumptionId, Binding, ColumnId, InputId, QuantityType, RootId};
use millrace_expressions::Expression;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Input {
    Direct(Binding),
    Assumption(AssumptionId),
}

/// Input declarations and named results may be supplied in either order.
#[derive(Debug, Default)]
pub struct Model {
    pub assumptions: Catalogue,
    inputs: BTreeMap<InputId, Input>,
    roots: BTreeMap<RootId, Expression>,
}

impl Model {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn input_count(&self) -> usize {
        self.inputs.len()
    }

    pub fn definition_count(&self) -> usize {
        self.roots.len()
    }

    /// Bind an ordinary quantity column with the same stable number as its input.
    pub fn bind(&mut self, id: InputId, quantity: QuantityType) -> Result<(), DuplicateInput> {
        self.declare(id, Input::Direct(Binding::column(ColumnId(id.0), quantity)))
    }

    pub fn declare(&mut self, id: InputId, input: Input) -> Result<(), DuplicateInput> {
        match self.inputs.entry(id) {
            Entry::Vacant(entry) => {
                entry.insert(input);
                Ok(())
            }
            Entry::Occupied(_) => Err(DuplicateInput(id)),
        }
    }

    /// Register a named result without replacing any existing definition.
    pub fn define(&mut self, root: RootId, expression: Expression) -> Result<(), DuplicateRoot> {
        match self.roots.entry(root) {
            Entry::Vacant(entry) => {
                entry.insert(expression);
                Ok(())
            }
            Entry::Occupied(_) => Err(DuplicateRoot(root)),
        }
    }

    #[inline]
    pub fn input(&self, id: InputId) -> Option<Input> {
        self.inputs.get(&id).copied()
    }

    #[inline]
    pub fn expression(&self, root: RootId) -> Option<&Expression> {
        self.roots.get(&root)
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

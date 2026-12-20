use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::error::Error;
use std::fmt;

use millrace_core::{InputId, QuantityType, RootId};
use millrace_expressions::Expression;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Input {
    pub id: InputId,
    pub quantity: QuantityType,
}

/// Input declarations and named results may be supplied in either order.
#[derive(Debug, Default)]
pub struct Model {
    inputs: BTreeMap<InputId, QuantityType>,
    roots: BTreeMap<RootId, Expression>,
}

impl Model {
    pub fn new() -> Self {
        Self::default()
    }

    /// Reject a second declaration without overwriting the first one.
    pub fn bind(&mut self, id: InputId, quantity: QuantityType) -> Result<(), DuplicateInput> {
        match self.inputs.entry(id) {
            Entry::Vacant(entry) => {
                entry.insert(quantity);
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
        self.inputs.get(&id).map(|&quantity| Input { id, quantity })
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

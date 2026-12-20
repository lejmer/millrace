use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::error::Error;
use std::fmt;

use crate::{InputId, QuantityType, RootId};

#[derive(Clone, Copy, Debug)]
pub(crate) enum Expression {
    Subtract { left: InputId, right: InputId },
}

/// An authored result and its input declarations. References may precede bindings.
#[derive(Debug)]
pub struct Model {
    pub(crate) root: RootId,
    pub(crate) expression: Expression,
    pub(crate) inputs: BTreeMap<InputId, QuantityType>,
}

impl Model {
    pub fn subtract(root: RootId, left: InputId, right: InputId) -> Self {
        Self {
            root,
            expression: Expression::Subtract { left, right },
            inputs: BTreeMap::new(),
        }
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
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DuplicateInput(pub InputId);

impl fmt::Display for DuplicateInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "duplicate declaration for {:?}", self.0)
    }
}

impl Error for DuplicateInput {}

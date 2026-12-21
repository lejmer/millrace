use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::error::Error;
use std::fmt;

use millrace_core::AssumptionId;
use millrace_symbols::{AssumptionRef, Binding};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Category {
    InitialCondition,
    Behaviour,
    Scenario,
    InstitutionalRule,
    Observation,
}

#[derive(Debug)]
pub struct Assumption {
    pub reference: AssumptionRef,
    pub name: String,
    pub category: Category,
    pub statement: String,
    pub scope: String,
    pub origin: String,
    pub rationale: String,
    pub binding: Binding,
}

/// One effective revision per premise for this model. Dynamic values may
/// vary by instance without changing the declaration or its revision.
#[derive(Debug, Default)]
pub struct Catalogue {
    entries: BTreeMap<AssumptionId, Assumption>,
}

impl Catalogue {
    pub fn insert(&mut self, assumption: Assumption) -> Result<(), DuplicateAssumption> {
        let id = assumption.reference.id;
        match self.entries.entry(id) {
            Entry::Vacant(entry) => {
                entry.insert(assumption);
                Ok(())
            }
            Entry::Occupied(_) => Err(DuplicateAssumption(id)),
        }
    }

    pub fn get(&self, id: AssumptionId) -> Option<&Assumption> {
        self.entries.get(&id)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Assumption> {
        self.entries.values()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DuplicateAssumption(pub AssumptionId);

impl fmt::Display for DuplicateAssumption {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "duplicate premise {:?}", self.0)
    }
}

impl Error for DuplicateAssumption {}

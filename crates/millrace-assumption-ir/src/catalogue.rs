use std::borrow::Cow;
use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::error::Error;
use std::fmt;

use millrace_core::AssumptionId;
use millrace_symbols::{AssumptionRef, InputBinding};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AssumptionCategory {
    InitialCondition,
    Behaviour,
    Scenario,
    InstitutionalRule,
    Observation,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AssumptionContentIr {
    Binding(InputBinding),
    Constraint(crate::ConstraintIr),
}

#[derive(Debug)]
pub struct AssumptionIr {
    pub reference: AssumptionRef,
    pub name: Cow<'static, str>,
    pub category: AssumptionCategory,
    pub statement: Cow<'static, str>,
    pub scope: Cow<'static, str>,
    pub origin: Cow<'static, str>,
    pub rationale: Cow<'static, str>,
    pub content: AssumptionContentIr,
}

/// One effective revision per premise for this model. Dynamic values may
/// vary by instance without changing the declaration or its revision.
#[derive(Debug, Default)]
pub struct AssumptionCatalogue {
    entries: BTreeMap<AssumptionId, AssumptionIr>,
}

impl AssumptionCatalogue {
    pub fn insert(&mut self, assumption: AssumptionIr) -> Result<(), DuplicateAssumption> {
        let id = assumption.reference.id;

        match self.entries.entry(id) {
            Entry::Vacant(entry) => {
                entry.insert(assumption);

                Ok(())
            }
            Entry::Occupied(_) => Err(DuplicateAssumption(id)),
        }
    }

    pub fn get(&self, id: AssumptionId) -> Option<&AssumptionIr> {
        self.entries.get(&id)
    }

    pub fn iter(&self) -> impl Iterator<Item = &AssumptionIr> {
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

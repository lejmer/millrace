use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::fmt;

use millrace_core::{AssumptionId, RootId};
use millrace_expression_ir::OperandIr;
use millrace_symbols::AssumptionRef;

/// Comparison of quantities of the same type. Equality also accepts Booleans.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Comparison {
    Equal,
    Less,
    AtMost,
    Greater,
    AtLeast,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PredicateIr {
    Holds(OperandIr),
    Compare {
        left: OperandIr,
        op: Comparison,
        right: OperandIr,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ConstraintIr {
    pub guard: Option<OperandIr>,
    pub predicate: PredicateIr,
}

impl ConstraintIr {
    /// Source order, including repeated uses. This does not evaluate either side.
    pub fn operands(self) -> impl Iterator<Item = OperandIr> {
        let (first, second) = match self.predicate {
            PredicateIr::Holds(value) => (value, None),
            PredicateIr::Compare { left, right, .. } => (left, Some(right)),
        };
        [self.guard, Some(first), second].into_iter().flatten()
    }
}

/// The role belongs to the use. A query cannot weaken another use.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConstraintRole {
    Candidate,
    Required,
    RequiredStatic,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ConstraintUseIr {
    pub root: RootId,
    pub reference: AssumptionRef,
    pub role: ConstraintRole,
}

type UseIndex = BTreeMap<(RootId, AssumptionId), (u32, ConstraintRole)>;

/// Index scope by the consuming output, independently of shared definitions.
#[derive(Debug, Default)]
pub struct ConstraintUses {
    required: UseIndex,
    candidates: UseIndex,
}

impl ConstraintUses {
    pub fn insert(&mut self, usage: ConstraintUseIr) -> Result<(), DuplicateConstraintUse> {
        let key = (usage.root, usage.reference.id);
        let (target, other) = if usage.role == ConstraintRole::Candidate {
            (&mut self.candidates, &self.required)
        } else {
            (&mut self.required, &self.candidates)
        };
        if other.contains_key(&key) {
            return Err(DuplicateConstraintUse(key.0, key.1));
        }
        let Entry::Vacant(slot) = target.entry(key) else {
            return Err(DuplicateConstraintUse(key.0, key.1));
        };
        slot.insert((usage.reference.revision, usage.role));
        Ok(())
    }

    pub fn required_for(&self, root: RootId) -> impl Iterator<Item = ConstraintUseIr> + '_ {
        Self::range(&self.required, root)
    }

    pub fn candidates_for(&self, root: RootId) -> impl Iterator<Item = ConstraintUseIr> + '_ {
        Self::range(&self.candidates, root)
    }

    fn range(index: &UseIndex, root: RootId) -> impl Iterator<Item = ConstraintUseIr> + '_ {
        index
            .range((root, AssumptionId(0))..=(root, AssumptionId(u64::MAX)))
            .map(move |(&(_, id), &(revision, role))| ConstraintUseIr {
                root,
                reference: AssumptionRef { id, revision },
                role,
            })
    }

    pub fn has_requirements(&self) -> bool {
        !self.required.is_empty()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DuplicateConstraintUse(pub RootId, pub AssumptionId);

impl fmt::Display for DuplicateConstraintUse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "duplicate use of {:?} at {:?}", self.1, self.0)
    }
}
impl std::error::Error for DuplicateConstraintUse {}

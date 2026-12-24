use std::collections::BTreeMap;

use millrace_assumption_ir::{AssumptionCatalogue, ConstraintUses};
use millrace_core::{ExpressionId, InputId, RootId};
use millrace_expression_ir::ExpressionIr;
use millrace_symbols::{AssumptionRef, InputBinding};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InputIr {
    Direct(InputBinding),
    Assumption(AssumptionRef),
}

/// A root is one use of a definition. Several roots can expose the same
/// expression. The maps describe declarations, including unresolved references.
#[derive(Debug, Default)]
pub struct ModelIr {
    pub checks: BTreeMap<RootId, CheckIr>,
    pub ledger: Option<crate::LedgerIr>,
    pub schedule: crate::ScheduleIr,
    pub assumptions: AssumptionCatalogue,
    pub constraints: ConstraintUses,
    pub inputs: BTreeMap<InputId, InputIr>,
    pub expressions: BTreeMap<ExpressionId, ExpressionIr>,
    pub roots: BTreeMap<RootId, ExpressionId>,
}

/// One activation per delivery to this single-valued inbox. Each reachable
/// column input needs an explicit origin. Fixed inputs retain their bindings.
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct CheckIr {
    pub reader: millrace_core::InstanceId,
    pub inbox: millrace_core::InboxId,
    pub inputs: BTreeMap<InputId, millrace_symbols::ObservationSource>,
}

use std::collections::BTreeMap;

use millrace_assumption_ir::Catalogue;
use millrace_core::{AssumptionId, ExpressionId, InputId, RootId};
use millrace_expression_ir::Expression;
use millrace_symbols::Binding;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Input {
    Direct(Binding),
    Assumption(AssumptionId),
}

/// A root is one use of a definition. Several roots can expose the same
/// expression. The maps describe declarations, including unresolved references.
#[derive(Debug, Default)]
pub struct ModelIr {
    pub assumptions: Catalogue,
    pub inputs: BTreeMap<InputId, Input>,
    pub expressions: BTreeMap<ExpressionId, Expression>,
    pub roots: BTreeMap<RootId, ExpressionId>,
}

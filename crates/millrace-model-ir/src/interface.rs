//! Exact model interface. Use maps are side tables and never enter numerical kernels.
use crate::ModelIr;
use millrace_core::{ExpressionId, InputId, RootId};
use millrace_expression_ir::OperandIr as Arg;
use millrace_source::SourceSpan;
use millrace_symbols::{ScalarValue as Scalar, Type as T};
use std::collections::BTreeMap as Map;
#[derive(Debug, Default)]
pub struct BoundModel {
    pub ir: ModelIr,
    pub port_sites: Map<InputId, SourceSpan>,
    pub ports: Map<String, (InputId, T)>,
    pub outputs: Map<String, (RootId, T)>,
    /// Stable qualified declaration identities, separate from dense execution slots.
    pub definitions: Map<millrace_symbols::Symbol, Arg>,
    pub origins: Map<ExpressionId, SourceSpan>,
    pub uses: Map<SourceSpan, Arg>,
    pub defaults: Map<String, Scalar>,
    pub contracts: Vec<Condition>,
    pub premise_roots: Map<String, RootId>,
    pub premises: Map<String, Premise>,
}
#[derive(Debug)]
pub struct Condition {
    pub output: Option<RootId>,
    pub port: Option<InputId>,
    pub test: RootId,
    pub post: bool,
    pub fixed: bool,
    pub span: SourceSpan,
}

#[derive(Debug)]
pub struct Premise {
    pub test: Arg,
    pub definition: SourceSpan,
    pub category: String,
    pub revision: u32,
    pub origin: Option<String>,
    pub rationale: Option<String>,
}

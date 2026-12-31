//! Exact model interface. Use maps are side tables and never enter numerical kernels.
use crate::ModelIr;
use millrace_core::{ExpressionId, InputId, RootId};
use millrace_expression_ir::OperandIr as Arg;
use millrace_source::SourceSpan;
use millrace_symbols::{ScalarValue as Scalar, Type as T};
use std::collections::BTreeMap as Map;

#[derive(Debug, Default)]
pub struct BoundModel {
    /// General pure definitions. Exact scalar selections may instead use
    /// the arithmetic graph for vector execution and symbolic derivation.
    pub computation: Option<Box<Computation>>,
    pub ir: ModelIr,
    /// Observation ports can be supplied by an experiment's eligible data view.
    pub observations: std::collections::BTreeSet<InputId>,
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
    pub revision: u64,
    pub origin: Option<String>,
    pub rationale: Option<String>,
}

/// One lexical use per compiled template. Population lanes share this table.
#[derive(Debug)]
pub struct ModelUse {
    pub site: SourceSpan,
    pub definition: millrace_symbols::Symbol,
    pub local: bool,
    pub outputs: Map<String, usize>,
}

#[derive(Debug, Default)]
pub struct Computation {
    /// Model-level samplers. Their hidden innovation ports are never public bindings.
    pub samples: Vec<crate::economy::SampleIr>,
    pub instances: Map<String, ModelUse>,
    pub constants: Vec<usize>,
    pub routines: millrace_expression_ir::routine::Routines,
    pub entries: Map<RootId, usize>,
    pub defaults: Map<InputId, millrace_expression_ir::routine::Data>,
    pub ports: Vec<InputId>,
    pub boundaries: Vec<usize>,
    pub before: usize,
    pub after: usize,
}

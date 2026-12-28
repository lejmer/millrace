//! Named owner definitions and their creation-time projection.
//! A resource reference is local to an owner. Only a pinned provider
//! can turn its request into an issued account in a selected scenario.
use crate::Computation;
use millrace_source::SourceSpan;
use millrace_symbols::{Symbol, Type, dynamics::Value};
use std::collections::BTreeMap as Map;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndpointIr {
    pub event: Symbol,
    pub fields: Vec<(String, Type)>,
    pub outgoing: bool,
    pub command: bool,
    pub observation: bool,
    /// A closed scenario must route even a conditionally used output.
    pub first_send: Option<SourceSpan>,
    pub site: SourceSpan,
}

pub struct CreationIr {
    pub computation: Box<Computation>,
    pub defaults: Map<String, usize>,
    pub ports: Map<String, (usize, Type)>,
    pub demands: Vec<usize>,
}

/// Entries into the creation program, in dependency order.
#[derive(Debug)]
pub struct SampleIr {
    pub name: String,
    pub shared: Option<String>,
    pub transform: SampleTransform,
    pub site: SourceSpan,
}

pub use millrace_symbols::clocks::CreationLaw;

#[derive(Debug)]
pub enum SampleTransform {
    Builtin {
        law: CreationLaw,
        arguments: Vec<usize>,
    },
    /// A pure routine with explicit input ports supplied by the runtime.
    Function {
        entry: usize,
        inputs: Box<[Innovation]>,
    },
}

#[derive(Clone, Debug)]
pub struct Innovation {
    pub name: String,
    pub port: usize,
    pub primitive: millrace_symbols::clocks::Primitive,
    pub site: SourceSpan,
}

pub struct ActorIr {
    pub samples: Vec<SampleIr>,
    pub creation: CreationIr,
    pub resources: Map<String, ResourceIr<usize>>,
    pub roles: Map<String, RoleIr<usize>>,
    pub site: SourceSpan,
}

pub struct OwnerIr {
    pub count: Option<usize>,
    pub definition: Symbol,
    pub arguments: Map<String, usize>,
    pub site: SourceSpan,
}

#[derive(Clone, Debug)]
pub struct LinkIr {
    pub source: String,
    pub destination: String,
    pub delay: crate::dynamics::Duration,
    pub site: SourceSpan,
}

#[derive(Clone, Debug)]
pub struct StartIr<T> {
    pub event: Symbol,
    pub fields: Map<String, Argument<T>>,
    pub site: SourceSpan,
}

pub struct PopulationIr {
    pub links: Map<String, LinkIr>,
    pub starts: Map<String, StartIr<usize>>,
    pub creation: CreationIr,
    pub owners: Map<String, OwnerIr>,
}

#[derive(Clone, Debug)]
pub struct ResourceIr<T> {
    pub account: Type,
    pub opening: T,
    pub site: SourceSpan,
}

#[derive(Clone, Debug)]
pub struct RoleIr<T> {
    pub mechanism: Symbol,
    pub arguments: Map<String, (Argument<T>, SourceSpan)>,
    pub site: SourceSpan,
}

#[derive(Clone, Debug)]
pub enum Argument<T> {
    Fixed(T),
    Handle(String),
    Posted(String),
    Available(String),
    Inventory(String),
    Principal(String),
}

/// Resolved configuration shared by source evaluation and Rust builders.
/// Fixed monetary values here, like ScenarioIr values, use storage units.
#[derive(Clone, Debug)]
pub struct InstanceIr {
    pub definition: Symbol,
    pub resources: Map<String, ResourceIr<Value>>,
    pub roles: Map<String, RoleIr<Value>>,
    pub site: SourceSpan,
}

#[derive(Clone, Debug, Default)]
pub struct EconomyIr {
    /// Counts are run-fixed. Absent entries are scalar owners.
    pub counts: Map<String, u32>,
    /// Sampled owners are materialised only with a pinned realisation.
    pub deferred: Map<String, DeferredIr>,
    pub links: Map<String, LinkIr>,
    pub starts: Map<String, StartIr<Value>>,
    pub units: Vec<String>,
    pub owners: Map<String, InstanceIr>,
}

#[derive(Clone, Debug)]
pub struct DeferredIr {
    pub definition: Symbol,
    pub site: SourceSpan,
    pub arguments: Map<String, millrace_expression_ir::routine::Data>,
    pub resources: Map<String, Type>,
    pub roles: Map<String, Symbol>,
}

/// Admission bound for a single fixed population selection across families.
pub const MAX_MEMBERS: u64 = 1_000_000;

/// Sparse exceptions to a shared scalar layout. Keys are local template
/// indices. Uniform values stay in the template, even for large domains.
#[derive(Default, serde::Serialize)]
pub struct FamiliesIr {
    pub clocks: Vec<millrace_symbols::clocks::Clock>,
    pub domains: Map<u32, millrace_symbols::dynamics::MemberDomain>,
    pub openings: Map<u32, Vec<i64>>,
    pub parameters: Map<(u32, usize), usize>,
    pub columns: Vec<Vec<Value>>,
    pub states: Map<u32, Vec<Value>>,
    pub ingress: Map<u64, u32>,
    pub sampled: bool,
}

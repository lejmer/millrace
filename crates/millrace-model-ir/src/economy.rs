//! Named singleton definitions and their creation-time projection.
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
    pub site: SourceSpan,
}

pub struct CreationIr {
    pub computation: Box<Computation>,
    pub defaults: Map<String, usize>,
    pub ports: Map<String, (usize, Type)>,
    pub demands: Vec<usize>,
}

pub struct ActorIr {
    pub creation: CreationIr,
    pub resources: Map<String, ResourceIr<usize>>,
    pub roles: Map<String, RoleIr<usize>>,
    pub site: SourceSpan,
}

pub struct OwnerIr {
    pub definition: Symbol,
    pub arguments: Map<String, usize>,
    pub site: SourceSpan,
}

pub struct PopulationIr {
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
    pub units: Vec<String>,
    pub owners: Map<String, InstanceIr>,
}

//! Shared immutable network tables. Hierarchy never participates in dispatch.
use millrace_expression_ir::network::Binding;
use millrace_symbols::dynamics::Value;
use millrace_symbols::network::{Definition, Link, Role, Subsystem};
use std::ops::Range;

#[derive(Debug)]
pub struct NetworkPlan {
    pub subsystems: Box<[Subsystem]>,
    pub intervals: Box<[Range<u32>]>,
    pub definitions: Box<[Definition]>,
    pub roles: Box<[Role]>,
    pub bindings: Box<[Option<Binding>]>,
    pub links: Box<[Link]>,
    pub responses: Box<[ResponsePlan]>,
    pub role_keys: Box<[(u64, u32)]>,
    pub link_keys: Box<[(u64, u32)]>,
    pub interface: [u8; 32],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Boundary {
    pub link: u64,
    pub from: u64,
    pub to: u64,
    pub outgoing: bool,
}

impl NetworkPlan {
    pub fn contains(&self, subsystem: u32, role: u32) -> bool {
        self.intervals.get(subsystem as usize).is_some_and(|range| {
            self.roles
                .get(role as usize)
                .is_some_and(|r| range.contains(&self.intervals[r.subsystem as usize].start))
        })
    }

    pub fn role(&self, key: u64) -> Option<usize> {
        self.role_keys
            .binary_search_by_key(&key, |x| x.0)
            .ok()
            .map(|i| self.role_keys[i].1 as usize)
    }

    pub fn link(&self, key: u64) -> Option<usize> {
        self.link_keys
            .binary_search_by_key(&key, |x| x.0)
            .ok()
            .map(|i| self.link_keys[i].1 as usize)
    }
}

#[derive(Debug)]
pub enum ResponsePlan {
    Pass,
    Multiply(i64),
    Threshold {
        minimum: i64,
        below: Value,
        otherwise: Value,
    },
    Population(Box<[Step]>),
    Constant(Value),
    Lottery {
        probability: f64,
        success: Value,
        failure: Value,
    },
}

#[derive(Debug)]
pub struct Step {
    pub minimum: i64,
    pub member: u64,
    pub total: i128,
}

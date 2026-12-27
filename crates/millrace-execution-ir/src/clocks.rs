//! Static cursor ranges and reverse dependencies, shared by every run.
use millrace_symbols::clocks::Clock;
use std::collections::BTreeMap;

#[derive(Debug)]
pub struct Schedule {
    pub templates: Vec<Template>,
    pub states: BTreeMap<u32, Vec<usize>>,
    pub positions: BTreeMap<u32, Vec<usize>>,
    pub accounts: BTreeMap<u32, Vec<usize>>,
    pub count: usize,
}

#[derive(Debug)]
pub struct Template {
    pub clock: Clock,
    pub first: usize,
    pub count: usize,
    pub routes: std::ops::Range<u32>,
    pub identity: u64,
}

//! Authoring data for a dynamic run. Source and Rust builders share this boundary.
use millrace_expression_ir::dynamics::{ActionIr, CallIr};
use millrace_symbols::dynamics::{
    Account, CancellationRule, Claim, Delivery, Driver, Kind, Process, Realisation, State,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScenarioIr {
    #[serde(default)]
    pub network: Option<Box<crate::network::NetworkIr>>,
    #[serde(default)]
    pub retention: Retention,
    #[serde(default)]
    pub market: crate::market::MarketIr,
    pub revision: u64,
    pub ticks_per_second: u32,
    pub start: u64,
    pub batch_limit: u32,
    pub work_limit: u64,
    pub actors: Vec<String>,
    #[serde(default)]
    pub state: Vec<State>,
    #[serde(default)]
    pub accounts: Vec<Account>,
    #[serde(default)]
    pub claims: Vec<Claim>,
    pub routes: Vec<RouteIr>,
    #[serde(default)]
    pub events: Vec<Delivery>,
    #[serde(default)]
    pub calendars: Vec<CalendarIr>,
    #[serde(default)]
    pub drivers: Vec<Driver>,
    #[serde(default)]
    pub realisation: Realisation,
    #[serde(default)]
    pub processes: Vec<Process>,
    #[serde(default)]
    pub cancellation: CancellationRule,
    #[serde(default)]
    pub kernel_revision: [u8; 32],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RouteIr {
    pub name: String,
    pub source: u32,
    pub recipient: u32,
    pub event: String,
    pub fields: Vec<Kind>,
    pub validity: Option<u64>,
    #[serde(default)]
    pub ordered: bool,
    pub call: Option<CallIr>,
    #[serde(default)]
    pub actions: Vec<ActionIr>,
}

/// An explicit civil mapping. Each date supplies all the possible UTC offsets
/// for the selected local instant, including gaps and repeated clock readings.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalendarIr {
    pub route: u32,
    pub minute: u16,
    pub batch: u32,
    pub dates: Vec<Date>,
    pub resolution: Resolution,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Date {
    pub midnight: u64,
    pub offsets: Vec<i32>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum Resolution {
    Reject,
    Earlier,
    Later,
    Skip,
}

use crate::Computation;
use millrace_source::SourceSpan;
use millrace_symbols::Type as T;
use std::collections::BTreeMap as Map;

#[derive(Debug)]
pub enum Role {
    Trigger(String),
    Observation {
        source: Option<String>,
        delay: Duration,
    },
    State,
    Parameter,
    Input,
    AccountRead {
        port: String,
        available: bool,
    },
    UniformOpen,
}

pub struct BoundaryIr {
    pub name: String,
    pub role: Role,
    pub ty: T,
    pub first: usize,
    pub width: usize,
    pub fields: Vec<T>,

    pub site: SourceSpan,
}

pub enum ProposalIr {
    Next(String, usize),
    Check(usize),
    Send {
        port: String,
        value: usize,
        site: SourceSpan,
    },
    Transfer {
        from: usize,
        to: usize,
        amount: usize,
    },
}

#[derive(Default)]
pub struct HandlerIr {
    pub site: Option<SourceSpan>,
    pub minute: Option<u16>,
    pub clock: Option<TriggerIr>,
    pub entries: Vec<HandlerDemandIr>,
    pub effects: Vec<(Option<usize>, ProposalIr)>,
    pub inbox: Option<String>,
    pub contracts: Option<(usize, usize)>,
    pub captures: std::ops::Range<usize>,
}

/// One typed expression, regardless of the number of fields in its event.
pub struct HandlerDemandIr {
    pub entry: usize,
    pub guard: Option<usize>,
    pub kind: DemandKind,
}

pub enum DemandKind {
    Mark {
        port: usize,
        name: String,
        shared: Option<String>,
        law: crate::economy::CreationLaw,
        arguments: Vec<usize>,
    },
    Sampler {
        name: String,
        shared: Option<String>,
        inputs: Box<[crate::economy::Innovation]>,
    },
    Scalar,
    Predicate,
    Event(std::sync::Arc<crate::economy::EndpointIr>),
}

pub struct ActivationIr {
    pub endpoints: Map<String, std::sync::Arc<crate::economy::EndpointIr>>,
    pub guards: std::ops::Range<usize>,
    pub defaults: Map<String, usize>,
    pub initial: Vec<(usize, Vec<usize>)>,
    pub computation: Box<Computation>,
    pub boundaries: Vec<BoundaryIr>,
    pub handlers: Vec<HandlerIr>,
    pub outputs: Map<String, usize>,
}

/// Full history is the default research contract. Required keeps the
/// dependencies inferred by lowering plus explicitly archived inboxes.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Retention {
    #[default]
    Full,
    Required {
        archive: Vec<u32>,
        trace: bool,
    },
}

#[derive(Clone, Copy, Debug)]
pub struct Duration {
    pub amount: u64,
    pub nanos: u64,
}

impl Duration {
    pub fn seconds(amount: u64) -> Self {
        Self { amount, nanos: 1_000_000_000 }
    }

    pub fn ticks(self, hz: u32) -> Option<u64> {
        let v = (self.amount as u128 * self.nanos as u128).checked_mul(hz as u128)?;

        if hz == 0 || !v.is_multiple_of(1_000_000_000) {
            return None;
        }

        u64::try_from(v / 1_000_000_000).ok().filter(|v| *v <= 1 << 62)
    }
}

pub enum TriggerIr {
    Periodic {
        period: Duration,
        after: Duration,
    },
    Process {
        name: String,
        law: ProcessLaw,
        shared: Option<String>,
    },
}

pub enum ProcessLaw {
    Replay,
    Intensity {
        rate: usize,
    },
    Renewal {
        rate: usize,
    },
}

//! Immutable, dense dispatch tables. An index is local to the pinned manifest.
use millrace_expression_ir::dynamics::{ActionIr, CallIr};
use millrace_symbols::dynamics::{
    Account, CancellationRule, Claim, Delivery, Driver, Kind, Process, Realisation, State,
};

#[derive(Debug)]
pub struct DispatchPlan {
    pub name: String,
    pub source: u32,
    pub recipient: u32,
    pub event: String,
    pub fields: Box<[Kind]>,
    pub validity: Option<u64>,
    pub ordered: bool,
    pub call: Option<CallIr>,
    pub actions: Box<[ActionIr]>,
}

#[derive(Debug)]
pub struct DynamicPlan(DynamicPlanTables, bool);

impl DynamicPlan {
    #[doc(hidden)]
    pub fn into_tables(self) -> DynamicPlanTables {
        self.0
    }

    /// Compiler boundary. Call only with validated, lowered tables.
    #[doc(hidden)]
    pub fn from_lowered(tables: DynamicPlanTables) -> Self {
        use millrace_expression_ir::dynamics::EffectIr;

        let cancellable = tables.routes.iter().flat_map(|r| r.actions.iter()).any(|a| {
            matches!(a.effect,EffectIr::Cancel(id) if id < millrace_symbols::dynamics::DeliveryOrigin::GENERATED_START)
        });

        Self(tables, cancellable)
    }

    /// Static inputs are already ordered by (time, ID). Only a plan that
    /// can remove an input by ID requires a mutable per-run copy.
    pub fn shared_inputs(&self) -> Option<&[Delivery]> {
        (!self.1).then_some(&self.events)
    }

    pub fn evolution_start(&self, process: usize) -> u64 {
        self.through.get(process).copied().unwrap_or(self.start)
    }
}

impl std::ops::Deref for DynamicPlan {
    type Target = DynamicPlanTables;

    fn deref(&self) -> &DynamicPlanTables {
        &self.0
    }
}

#[derive(Debug)]
pub struct DynamicPlanTables {
    pub clocks: Option<Box<crate::clocks::Schedule>>,
    pub families: Option<Box<crate::families::FamilyPlan>>,
    pub network: Option<Box<crate::network::NetworkPlan>>,
    pub trace: bool,
    pub actor_ids: Box<[millrace_core::InstanceId]>,
    pub market: crate::market::MarketPlan,
    pub digest: [u8; 32],
    pub refinement_class: [u8; 32],
    pub kernel_revision: [u8; 32],
    pub revision: u64,
    pub hz: u32,
    pub start: u64,
    pub batch_limit: u32,
    pub work_limit: u64,
    pub actors: Box<[String]>,
    pub state: Box<[State]>,
    pub accounts: Box<[Account]>,
    pub claims: Box<[Claim]>,
    pub routes: Box<[DispatchPlan]>,
    pub route_ids: Box<[millrace_core::InboxId]>,
    pub history_needs: Box<[HistoryNeed]>,
    pub events: Box<[Delivery]>,
    pub drivers: Box<[Driver]>,
    pub processes: Box<[Process]>,
    /// Empty for fully simulated scenarios. Otherwise each entry gives the
    /// start of continuous evolution, in canonical ticks.
    pub through: Box<[u64]>,
    pub integration: IntegrationPlan,
    pub realisation: Realisation,
    pub cancellation: CancellationRule,
}

/// Indices address earlier Boolean results of the same activation.
/// A skipped nested predicate is false. Other skipped values are absent.
#[derive(Clone, Debug)]
pub struct Demand {
    pub entry: usize,
    pub guard: Option<usize>,
    pub shape: OutputShape,
}

#[derive(Clone, Debug)]
pub enum OutputShape {
    Scalar,
    Predicate,
    Event(usize),
    Mark(Mark),
    /// The pure result stays in the activation cache. It need not fit a wire scalar.
    Sampler(Box<[DrawPort]>),
}

#[derive(Clone, Copy, Debug)]
pub struct DrawPort {
    pub port: usize,
    pub site: u64,
    pub shared: bool,
    pub primitive: millrace_symbols::clocks::Primitive,
}

#[derive(Clone, Copy, Debug)]
pub struct Mark {
    pub port: usize,
    pub site: u64,
    pub shared: bool,
    pub law: millrace_symbols::clocks::CreationLaw,
    pub arguments: [usize; 3],
}

impl OutputShape {
    pub fn width(&self) -> usize {
        match self {
            Self::Scalar | Self::Predicate | Self::Mark(_) => 1,
            Self::Event(n) => *n,
            Self::Sampler(_) => 0,
        }
    }
}

pub struct RoutineKernelPlan {
    pub draws: Vec<DrawPort>,
    pub demands: Vec<Demand>,
    pub program: usize,
    pub before: Option<usize>,
    pub after: usize,
    pub outputs: Vec<Kind>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct HistoryNeed {
    pub archive: bool,
    pub latest: bool,
    pub window: Option<u64>,
}

/// Coordinate indices packed by weak dependency component. The grid
/// monitors, when present, form one leading synchronous group.
#[derive(Debug)]
pub struct IntegrationPlan {
    /// Empty when no process changes time.
    pub clock_sources: Box<[bool]>,
    pub members: Box<[usize]>,
    pub groups: Box<[IntegrationGroup]>,
    pub monotone_guards: Box<[usize]>,
    pub shortest_step: u64,
}

#[derive(Debug)]
pub struct IntegrationGroup {
    pub members: std::ops::Range<usize>,
    pub max_step: u64,
    pub grid: bool,
}

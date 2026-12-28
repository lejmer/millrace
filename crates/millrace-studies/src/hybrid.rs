//! Prepare observed publications once per scenario. The scheduler owns
//! delivery, trial rollback and commit. Workers never reopen a provider.
use millrace_base::Cancellation;
use millrace_core::ColumnId;
use millrace_data::{Access, Error, Fact, Observation, Snapshot, Time};
use millrace_diagnostics::dynamics::{Failure, Fault};
use millrace_execution_ir::dynamics::DynamicPlan;
use millrace_model_ir::{data::StreamPin, dynamics::ScenarioIr, economy::FamiliesIr};
use millrace_symbols::{
    ScalarValue, Type,
    dynamics::{Delivery, DeliveryOrigin, Payload, Value},
    time::Frequency,
};
use sha2::{Digest, Sha256};
use std::ops::Range;

pub struct Field {
    pub column: ColumnId,
    pub ty: Type,
    /// Explicit conversion from exact decimal storage to a floating process input.
    pub approximate: bool,
}

pub struct Feed<'a> {
    pub snapshot: &'a Snapshot,
    pub frequency: Frequency,
    pub access: &'a dyn Access,
    pub authority: [u8; 32],
    pub route: u32,
    pub entity: u64,
    pub events: Range<u64>,
    pub deliveries: Range<Time>,
    pub fields: &'a [Field],
}

#[derive(Debug)]
pub enum Rejection {
    Data(Error),
    Scenario(Failure),
    Binding {
        route: u32,
        fault: Fault,
    },
}

impl From<Error> for Rejection {
    fn from(error: Error) -> Self {
        Self::Data(error)
    }
}

/// A revision has a new delivery ID and retains its economic occurrence.
/// Source, entity and event key stay stable across access changes and
/// insertion of unrelated rows. Compilation rejects duplicate deliveries.
fn identity(source: u64, fact: Fact, route: u32) -> (u64, u64) {
    let mut hash = Sha256::new()
        .chain_update(b"millrace.publication")
        .chain_update(source.to_le_bytes())
        .chain_update(fact.key.entity.to_le_bytes())
        .chain_update(fact.key.event.to_le_bytes())
        .chain_update(fact.key.sequence.to_le_bytes());

    let occurrence = u64::from_le_bytes(hash.clone().finalize()[..8].try_into().unwrap());

    hash.update(route.to_le_bytes());
    hash.update(fact.revision.to_le_bytes());

    let id = u64::from_le_bytes(hash.finalize()[..8].try_into().unwrap());

    (id & (DeliveryOrigin::CALENDAR_START - 1), occurrence)
}

impl Field {
    fn value(&self, row: Observation<'_>) -> Result<Option<Value>, Error> {
        Ok(row.value(self.column, &self.ty)?.map(|v| match v {
            ScalarValue::Integer(i) => Value::Int(i),
            ScalarValue::Boolean(b) => Value::Bool(b),
            ScalarValue::Ratio { numerator, denominator } if self.approximate => {
                Value::Real(numerator as f64 / denominator as f64)
            }
            ScalarValue::Ratio { numerator, denominator } => Value::Ratio { numerator, denominator },
        }))
    }
}

impl Feed<'_> {
    fn reject(&self, fault: Fault) -> Rejection {
        Rejection::Binding { route: self.route, fault }
    }

    fn bind(
        &self,
        scenario: &mut ScenarioIr,
        work: &mut usize,
        stop: &dyn Cancellation,
    ) -> Result<StreamPin, Rejection> {
        let route = scenario
            .routes
            .get(self.route as usize)
            .ok_or_else(|| self.reject(Fault::Missing))?;

        if route.ordered || route.fields.len() != self.fields.len() || self.fields.is_empty() {
            return Err(self.reject(Fault::Incompatible));
        }

        if self.frequency.hz() != scenario.ticks_per_second
            || self.deliveries.start.tick < scenario.start
            || self.events.is_empty()
            || self.deliveries.is_empty()
        {
            return Err(self.reject(Fault::InvalidTime));
        }

        for (f, kind) in self.fields.iter().zip(&route.fields) {
            let actual = self.snapshot.ty(f.column)?;

            if actual != &f.ty || millrace_type_checker::dynamics::publication_kind(actual, f.approximate) != Ok(*kind)
            {
                return Err(self.reject(Fault::Type));
            }
        }

        let mut values = Vec::new();

        values
            .try_reserve_exact(self.fields.len())
            .map_err(|_| self.reject(Fault::Exhausted))?;

        let initial = scenario.events.len();
        let end = self.deliveries.end;

        let cutoff = if end.batch == 0 {
            Time::new(end.tick - 1, u32::MAX)
        } else {
            Time::new(end.tick, end.batch - 1)
        };

        let view = self.snapshot.view(cutoff, self.access);

        // Charge every candidate cell, even when the observer cannot see
        // a particular row. Check before extending the delivery schedule.
        let width = self.fields.len();
        let initial_rows = *work / width;
        let mut rows = initial_rows;

        view.publications(
            self.entity,
            self.events.clone(),
            &mut rows,
            stop,
            |row| -> Result<(), Rejection> {
                let at = row.available();

                if !self.deliveries.contains(&at) {
                    return Ok(());
                }

                let fact = row.fact();

                let (id, occurrence) = identity(row.source().0, fact, self.route);

                values.clear();

                for f in self.fields {
                    values.push(f.value(row)?.ok_or_else(|| self.reject(Fault::Missing))?);
                }

                scenario.events.try_reserve(1).map_err(|_| self.reject(Fault::Exhausted))?;

                scenario.events.push(Delivery {
                    id,
                    occurrence,
                    revision: u64::from(fact.revision),
                    route: self.route,
                    occurred: fact.key.event,
                    at,
                    precedence: None,
                    fields: Payload::from_slice(&values),
                });

                Ok(())
            },
        )?;

        *work -= (initial_rows - rows) * width;

        if initial == scenario.events.len() {
            return Err(self.reject(Fault::Missing));
        }

        Ok(StreamPin {
            snapshot: self.snapshot.fingerprint(),
            authority: self.authority,
            entity: self.entity,
            route: self.route,
            events: self.events.clone(),
            deliveries: self.deliveries.clone(),
            columns: self.fields.iter().map(|f| f.column.0).collect(),
        })
    }
}

/// Adjacent bindings for the same route must tile a single delivery
/// interval. The work bound counts candidate cells across all feeds.
pub fn compile(
    mut scenario: ScenarioIr,
    feeds: &[Feed<'_>],
    mut work: usize,
    stop: &dyn Cancellation,
) -> Result<DynamicPlan, Rejection> {
    stop.check().map_err(Error::from)?;

    let mut ordered: Vec<_> = feeds.iter().collect();

    ordered.sort_unstable_by_key(|f| (f.route, f.deliveries.start));

    for pair in ordered.windows(2) {
        let [a, b] = pair else {
            unreachable!()
        };

        if a.route == b.route && a.deliveries.end != b.deliveries.start {
            return Err(b.reject(if a.deliveries.end > b.deliveries.start {
                Fault::Conflict
            } else {
                Fault::Missing
            }));
        }
    }

    for event in &scenario.events {
        let i = ordered.partition_point(|f| (f.route, f.deliveries.start) <= (event.route, event.at));

        if i > 0 {
            let f = ordered[i - 1];

            if f.route == event.route && f.deliveries.contains(&event.at) {
                return Err(f.reject(Fault::Conflict));
            }
        }
    }

    let pins = ordered
        .into_iter()
        .map(|f| f.bind(&mut scenario, &mut work, stop))
        .collect::<Result<Vec<_>, _>>()?;

    stop.check().map_err(Error::from)?;

    millrace_compilation::dynamics::compile_pinned(scenario, FamiliesIr::default(), &pins).map_err(Rejection::Scenario)
}

use super::Live;
use crate::{Reply, fail};
use millrace::dynamics::{Outcome, Record};
use millrace_protocol::host::PAGE;
use serde_json::{Value, json};

impl Live<'_> {
    pub fn snapshot(&self, actor: Option<u32>) -> Value {
        if let Some(actor) = actor {
            let plan = self.run.plan();

            let accounts: Vec<_> = plan
                .accounts
                .iter()
                .enumerate()
                .filter(|(_, a)| a.owner == actor)
                .map(|(i, a)| json!({"account":i,"unit":a.unit,"balance":self.run.balances()[i]}))
                .collect();

            let routes: Vec<_> = plan
                .routes
                .iter()
                .enumerate()
                .filter(|(_, r)| r.recipient == actor)
                .map(|(i, r)| {
                    json!({
                        "route": i, "name": r.name, "fields": r.fields,
                        "archived": plan.history_needs[i].archive,
                        "messages": self.run.inbox(actor, i as u32).ok().map(|q|q.len())
                    })
                })
                .collect();

            return json!({
                "tick": self.run.tick(), "actor":actor, "name":plan.actors[actor as usize],
                "accounts": accounts, "routes": routes
            });
        }

        let mut value = self.status();
        let balances = self.run.balances();
        let cells = self.run.state();

        value["balance_count"] = json!(balances.len());
        value["state_count"] = json!(cells.len());
        value["balances"] = json!(&balances[..PAGE.min(balances.len())]);
        value["state"] = json!(&cells[..PAGE.min(cells.len())]);
        value["trades"] = json!(self.run.market().trades.len());
        value["changes"] = json!(self.run.changes().len());
        value["evidence"] = json!(self.run.evidence());

        value
    }

    pub fn columns(&self, version: u64, offset: usize) -> Reply {
        self.check(version)?;

        let balances = self.run.balances();
        let cells = self.run.state();

        if offset > balances.len().max(cells.len()) {
            return Err(fail("range"));
        }

        let end = offset.saturating_add(PAGE);
        let accounts = &self.run.plan().accounts[offset.min(balances.len())..end.min(balances.len())];

        Ok(json!({
            "version": version, "offset": offset, "balance_count": balances.len(), "state_count": cells.len(),
            "units": accounts.iter().map(|a|a.unit).collect::<Vec<_>>(),
            "owners": accounts.iter().map(|a|a.owner).collect::<Vec<_>>(),
            "balances": &balances[offset.min(balances.len())..end.min(balances.len())],
            "state": &cells[offset.min(cells.len())..end.min(cells.len())]
        }))
    }

    pub fn inbox(&self, actor: Option<u32>, route: u32, offset: usize) -> Reply {
        let Some(port) = self.run.plan().routes.get(route as usize) else {
            return Err(fail("denied"));
        };

        let queue = self
            .run
            .inbox(actor.unwrap_or(port.recipient), route)
            .map_err(|_| fail("denied"))?;

        if offset > queue.len() {
            return Err(fail("range"));
        }

        Ok(
            json!({"offset":offset,"total":queue.len(),"messages":queue.iter().skip(offset).take(PAGE).collect::<Vec<_>>()}),
        )
    }

    pub fn record_at(&self, index: usize) -> Option<Value> {
        self.run.trace().from_index(index).next().map(|r| self.record(r))
    }

    pub(super) fn record(&self, r: Record) -> Value {
        let mut value = json!(r);

        if let Outcome::Market(i) = r.outcome {
            value["market"] = json!(self.run.market().events[i]);
        }

        value
    }

    pub fn page(&self, offset: usize) -> Reply<Vec<Value>> {
        let trace = self.run.trace();

        if offset > trace.len() {
            return Err(fail("range"));
        }

        Ok(trace.from_index(offset).take(PAGE).map(|r| self.record(r)).collect())
    }

    // Keep ordinary records typed. Only market records have separate payloads.
    pub fn evidence_page(&self, start: usize) -> Vec<(Record, Option<Value>)> {
        self.run
            .trace()
            .from_index(start)
            .take(PAGE)
            .map(|r| {
                let event = if let Outcome::Market(i) = r.outcome {
                    Some(json!(self.run.market().events[i]))
                } else {
                    None
                };

                (r, event)
            })
            .collect()
    }

    pub fn summary(&self) -> Value {
        json!({
            "tick": self.run.tick(), "sequence": self.run.sequence(), "balances": self.run.balances(),
            "state": self.run.state(), "evidence": self.run.evidence(), "pending": self.run.pending(),
            "changes": self.run.changes(), "trades": self.run.market().trades
        })
    }
}

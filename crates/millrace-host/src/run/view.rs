use super::{Live, Table, directory::Directory};
use crate::{Reply, fail};
use millrace::dynamics::{Outcome, Record};
use millrace_protocol::host::PAGE;
use serde_json::{Value, json};

impl Table<'_> {
    pub fn snapshot(&self, run: u64, actor: Option<u32>) -> Reply {
        let live = self.get(run)?;
        let scope = actor.map(|a| (a, self.directory.get_or_init(|| Directory::new(live.run.plan()))));

        Ok(live.snapshot(scope))
    }
}

impl Live<'_> {
    fn snapshot(&self, scope: Option<(u32, &Directory)>) -> Value {
        if let Some((actor, directory)) = scope {
            let (owned, incoming) = directory.slots(actor);

            let plan = self.run.plan();

            let accounts: Vec<_> = owned
                .iter()
                .map(|&i| {
                    let a = &plan.accounts[i as usize];

                    json!({"account":i,"unit":a.unit,"balance":self.run.balances()[i as usize]})
                })
                .collect();

            let routes: Vec<_> = incoming
                .iter()
                .map(|&i| {
                    let r = plan.route(i);

                    json!({
                        "route":i,"name":r.name,"fields":r.fields,
                        "archived":plan.history_needs[r.template as usize].archive,
                        "messages":self.run.inbox(actor,i).ok().map(|q|q.len())
                    })
                })
                .collect();

            return json!({
                "tick": self.run.tick(), "actor":actor, "name":plan.actor_name(actor),
                "member_key":plan.actor_info(actor).1.map(|key|key.to_string()),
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

    pub fn inbox(&self, actor: Option<u32>, route: u32, offset: usize) -> Reply {
        if self.run.plan().route_ids.get(route as usize).is_none() {
            return Err(fail("denied"));
        };

        let queue = self
            .run
            .inbox(actor.unwrap_or_else(|| self.run.plan().route(route).recipient), route)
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
        let balances = self.run.balances();
        let cells = self.run.state();
        let changes = self.run.changes();
        let trades = &self.run.market().trades;

        // Full equality includes all tails, even when previews match.
        use sha2::{Digest, Sha256};

        let mut digest = Sha256::new();

        serde_json::to_writer(&mut digest, &(balances, cells, changes, trades)).expect("serializable state");

        json!({
            "tick":self.run.tick(),"sequence":self.run.sequence(),"evidence":self.run.evidence(),
            "pending":self.run.pending(),"digest":format!("{:x}",digest.finalize()),
            "balance_count":balances.len(),"state_count":cells.len(),"change_count":changes.len(),"trade_count":trades.len(),
            "balances":&balances[..balances.len().min(PAGE)],"state":&cells[..cells.len().min(PAGE)],
            "changes":&changes[..changes.len().min(PAGE)],"trades":&trades[..trades.len().min(PAGE)]
        })
    }
}

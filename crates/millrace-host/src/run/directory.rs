//! Dense per-actor ranges, constructed only for the first participant.
use millrace::dynamics::DynamicPlan;

struct Index {
    ends: Vec<usize>,
    slots: Vec<u32>,
}

impl Index {
    fn new(n: usize, owners: impl ExactSizeIterator<Item = u32> + Clone + DoubleEndedIterator) -> Self {
        let mut ends = vec![0; n + 1];

        for owner in owners.clone() {
            ends[owner as usize] += 1;
        }

        for i in 1..n {
            ends[i] += ends[i - 1];
        }

        let mut slots = vec![0; owners.len()];

        for (slot, owner) in owners.enumerate().rev() {
            let next = &mut ends[owner as usize];

            // Positions initially hold the exclusive end. Fill backwards.
            *next -= 1;
            slots[*next] = slot as u32;
        }

        ends[n] = slots.len();

        Self { ends, slots }
    }

    fn get(&self, actor: u32) -> &[u32] {
        let i = actor as usize;

        &self.slots[self.ends[i]..self.ends[i + 1]]
    }
}

pub struct Directory {
    accounts: Index,
    routes: Index,
}

impl Directory {
    pub fn new(plan: &DynamicPlan) -> Self {
        let n = plan.actor_ids.len();

        Self {
            accounts: Index::new(n, plan.accounts.iter().map(|a| a.owner)),
            routes: Index::new(n, (0..plan.route_ids.len() as u32).map(|id| plan.route(id).recipient)),
        }
    }

    pub fn slots(&self, actor: u32) -> (&[u32], &[u32]) {
        (self.accounts.get(actor), self.routes.get(actor))
    }
}

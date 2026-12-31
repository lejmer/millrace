//! Dense per-actor ranges, constructed only for the first participant.
use millrace::dynamics::DynamicPlan;

struct Index {
    ends: Vec<usize>,
    slots: Vec<usize>,
}

impl Index {
    fn new(n: usize, owners: impl ExactSizeIterator<Item = usize> + Clone + DoubleEndedIterator) -> Self {
        let mut ends = vec![0; n + 1];

        for owner in owners.clone() {
            ends[owner] += 1;
        }

        for i in 1..n {
            ends[i] += ends[i - 1];
        }

        let mut slots = vec![0; owners.len()];

        for (slot, owner) in owners.enumerate().rev() {
            let next = &mut ends[owner];

            // Positions initially hold the exclusive end. Fill backwards.
            *next -= 1;
            slots[*next] = slot;
        }

        ends[n] = slots.len();

        Self { ends, slots }
    }

    fn get(&self, actor: usize) -> &[usize] {
        let i = actor;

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
            routes: Index::new(n, (0..plan.route_ids.len()).map(|id| plan.route(id).recipient)),
        }
    }

    pub fn slots(&self, actor: usize) -> (&[usize], &[usize]) {
        (self.accounts.get(actor), self.routes.get(actor))
    }
}

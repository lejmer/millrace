//! One wake-up per active rolling window. Expiry is derived from committed
//! data and consumes neither simulation ticks nor stochastic occurrences.
use millrace_execution_ir::dynamics::{DynamicPlan, HistoryNeed};
use millrace_symbols::dynamics::Delivery;
use std::{
    cmp::Reverse,
    collections::{BinaryHeap, VecDeque},
};

pub(super) type Inbox = VecDeque<Delivery>;

#[derive(Default)]
pub(super) struct Expirations(BinaryHeap<Reverse<(u64, u32)>>);

fn minimum(need: HistoryNeed) -> usize {
    // Keep the runner-up to diagnose a tie for latest.
    if need.latest {
        2
    } else {
        0
    }
}

impl Expirations {
    fn schedule(&mut self, route: u32, need: HistoryNeed, inbox: &Inbox) {
        if !need.archive
            && inbox.len() > minimum(need)
            && let Some(window) = need.window
            && let Some(expiry) = inbox[0].at.tick.checked_add(window).and_then(|v| v.checked_add(1))
        {
            self.0.push(Reverse((expiry, route)));
        }
    }

    pub fn rebuild(plan: &DynamicPlan, inboxes: &[Inbox]) -> Self {
        let mut result = Self::default();

        for (i, inbox) in inboxes.iter().enumerate() {
            let route = plan.history_route(i);

            result.schedule(route, plan.history_needs[plan.route(route).template as usize], inbox)
        }

        result
    }

    pub fn advance(&mut self, plan: &DynamicPlan, inboxes: &mut [Inbox], now: u64) {
        while let Some(&Reverse((when, route))) = self.0.peek() {
            if when > now {
                break;
            }

            self.0.pop();

            let need = plan.history_needs[plan.route(route).template as usize];
            let inbox = &mut inboxes[plan.history_slot(route).unwrap()];
            let window = need.window.unwrap();

            while inbox.len() > minimum(need) && now - inbox[0].at.tick > window {
                inbox.pop_front();
            }

            self.schedule(route, need, inbox);
        }
    }

    pub fn commit(&mut self, inbox: &mut Inbox, need: HistoryNeed, e: &mut Delivery) {
        if !need.archive && need.window.is_none() {
            if !need.latest {
                return;
            }

            if inbox.len() == 2 {
                inbox.pop_front();
            }
        }

        let first = inbox.len() == minimum(need);

        if inbox.capacity() == 0 {
            inbox.reserve_exact(1)
        }

        inbox.push_back(Delivery { fields: std::mem::take(&mut e.fields), ..*e });

        if first {
            self.schedule(e.route, need, inbox)
        }
    }
}

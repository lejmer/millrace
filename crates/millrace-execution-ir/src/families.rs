//! Prefix offsets translate between compact physical slots and shared
//! definitions. A scalar has width one even when it receives many messages.
use crate::dynamics::{DispatchPlan, DynamicPlan};
use millrace_symbols::dynamics::{MemberDomain, State, Value};
use std::{borrow::Cow, collections::BTreeMap, ops::Range};

#[derive(Debug)]
pub struct Axis(Box<[u32]>);

impl Axis {
    pub fn new(widths: impl Iterator<Item = u32>) -> Option<Self> {
        let mut offsets = vec![0u32];

        for width in widths {
            offsets.push(offsets.last()?.checked_add(width)?);
        }

        Some(Self(offsets.into()))
    }

    pub fn size(&self) -> usize {
        *self.0.last().unwrap() as usize
    }

    pub fn range(&self, template: u32) -> Range<u32> {
        let i = template as usize;

        self.0[i]..self.0[i + 1]
    }

    pub fn slot(&self, template: u32, lane: u32) -> u32 {
        let r = self.range(template);

        if r.len() == 1 {
            return r.start;
        }

        assert!(lane < r.end - r.start);

        r.start + lane
    }

    pub fn locate(&self, slot: u32) -> (u32, u32) {
        let i = self.0.partition_point(|&offset| offset <= slot) - 1;

        (i as u32, slot - self.0[i])
    }
}

#[derive(Debug)]
pub struct FamilyPlan {
    /// Original graph identities for compact client inspection.
    pub actor_templates: Box<[millrace_core::InstanceId]>,
    pub route_templates: Box<[millrace_core::InboxId]>,
    pub actors: Axis,
    pub states: Axis,
    pub accounts: Axis,
    pub positions: Axis,
    pub mandates: Axis,
    pub routes: Axis,
    pub histories: Axis,
    pub domains: BTreeMap<u32, MemberDomain>,
    pub initial: BTreeMap<u32, Vec<Value>>,
    pub parameters: BTreeMap<(u32, usize), usize>,
    pub columns: Vec<Vec<Value>>,
    pub sampled: bool,
}

pub struct Route<'a> {
    pub template: u32,
    pub lane: u32,
    pub source: u32,
    pub recipient: u32,
    pub body: &'a DispatchPlan,
}

impl std::ops::Deref for Route<'_> {
    type Target = DispatchPlan;

    fn deref(&self) -> &DispatchPlan {
        self.body
    }
}

impl DynamicPlan {
    pub fn route(&self, id: u32) -> Route<'_> {
        if let Some(f) = &self.families {
            let (template, lane) = f.routes.locate(id);

            let body = &self.routes[template as usize];
            let source = f.actors.slot(body.source, lane);
            let recipient = f.actors.slot(body.recipient, lane);

            return Route {
                template,
                lane: recipient - f.actors.range(body.recipient).start,
                source,
                recipient,
                body,
            };
        }

        let body = &self.routes[id as usize];

        Route {
            template: id,
            lane: 0,
            source: body.source,
            recipient: body.recipient,
            body,
        }
    }

    pub fn targets(&self, template: u32, lane: u32) -> Range<u32> {
        if let Some(f) = &self.families {
            let r = &self.routes[template as usize];

            if !f.domains.contains_key(&r.source) {
                return f.routes.range(template);
            }

            let slot = f.routes.slot(template, lane);

            return slot..slot + 1;
        }

        template..template + 1
    }

    pub fn history_len(&self) -> usize {
        self.families.as_ref().map_or(self.route_ids.len(), |f| f.histories.size())
    }

    pub fn history_slot(&self, route: u32) -> Option<usize> {
        let Some(f) = &self.families else {
            return Some(route as usize);
        };

        if f.histories.size() == 0 {
            return None;
        }

        let (template, lane) = f.routes.locate(route);

        let range = f.histories.range(template);

        (!range.is_empty()).then_some((range.start + lane) as usize)
    }

    pub fn history_route(&self, slot: usize) -> u32 {
        let Some(f) = &self.families else {
            return slot as u32;
        };

        let (template, lane) = f.histories.locate(slot as u32);

        f.routes.slot(template, lane)
    }

    pub fn state_len(&self) -> usize {
        self.families.as_ref().map_or(self.state.len(), |f| f.states.size())
    }

    pub fn state_info(&self, id: u32) -> (u32, &State, Value) {
        if let Some(f) = &self.families {
            let (template, lane) = f.states.locate(id);

            let s = &self.state[template as usize];

            let initial = f.initial.get(&template).map_or_else(
                || match s.initial {
                    Value::Account(i) => Value::Account(f.accounts.slot(i, lane)),
                    v => v,
                },
                |col| col[lane as usize],
            );

            return (f.actors.slot(s.owner, lane), s, initial);
        }

        let s = &self.state[id as usize];

        (s.owner, s, s.initial)
    }

    pub fn actor_info(&self, id: u32) -> (&str, Option<u64>) {
        if let Some(f) = &self.families {
            let (template, lane) = f.actors.locate(id);

            return (&self.actors[template as usize], f.domains.get(&template).map(|d| d.key(lane)));
        }

        (&self.actors[id as usize], None)
    }

    pub fn actor_name(&self, id: u32) -> Cow<'_, str> {
        let (name, key) = self.actor_info(id);

        match key {
            Some(k) => format!("{name}[{k}]").into(),
            None => name.into(),
        }
    }

    pub fn route_name(&self, id: u32) -> Cow<'_, str> {
        let r = self.route(id);

        if self.families.is_some()
            && let Some(key) = self.actor_info(r.recipient).1.or_else(|| self.actor_info(r.source).1)
        {
            return format!("{}[{key}]", r.name).into();
        }

        r.body.name.as_str().into()
    }
}

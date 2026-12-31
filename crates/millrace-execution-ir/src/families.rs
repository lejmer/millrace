//! Prefix offsets translate between compact physical slots and shared
//! definitions. A scalar has width one even when it receives many messages.
use crate::dynamics::{DispatchPlan, DynamicPlan};
use millrace_symbols::dynamics::{MemberDomain, State, Value};
use std::{borrow::Cow, collections::BTreeMap, ops::Range};

#[derive(Debug)]
pub struct Axis(Box<[usize]>);

impl Axis {
    pub fn new(widths: impl Iterator<Item = usize>) -> Option<Self> {
        let mut offsets = vec![0usize];

        for width in widths {
            offsets.push(offsets.last()?.checked_add(width)?);
        }

        Some(Self(offsets.into()))
    }

    pub fn size(&self) -> usize {
        *self.0.last().unwrap()
    }

    pub fn range(&self, template: usize) -> Range<usize> {
        let i = template;

        self.0[i]..self.0[i + 1]
    }

    pub fn slot(&self, template: usize, lane: usize) -> usize {
        let r = self.range(template);

        if r.len() == 1 {
            return r.start;
        }

        assert!(lane < r.end - r.start);

        r.start + lane
    }

    pub fn locate(&self, slot: usize) -> (usize, usize) {
        let i = self.0.partition_point(|&offset| offset <= slot) - 1;

        (i, slot - self.0[i])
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
    pub domains: BTreeMap<usize, MemberDomain>,
    pub initial: BTreeMap<usize, Vec<Value>>,
    pub parameters: BTreeMap<(usize, usize), usize>,
    pub columns: Vec<Vec<Value>>,
    pub sampled: bool,
}

pub struct Route<'a> {
    pub template: usize,
    pub lane: usize,
    pub source: usize,
    pub recipient: usize,
    pub body: &'a DispatchPlan,
}

impl std::ops::Deref for Route<'_> {
    type Target = DispatchPlan;

    fn deref(&self) -> &DispatchPlan {
        self.body
    }
}

impl DynamicPlan {
    pub fn route(&self, id: usize) -> Route<'_> {
        if let Some(f) = &self.families {
            let (template, lane) = f.routes.locate(id);

            let body = &self.routes[template];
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

        let body = &self.routes[id];

        Route {
            template: id,
            lane: 0,
            source: body.source,
            recipient: body.recipient,
            body,
        }
    }

    pub fn targets(&self, template: usize, lane: usize) -> Range<usize> {
        if let Some(f) = &self.families {
            let r = &self.routes[template];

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

    pub fn history_slot(&self, route: usize) -> Option<usize> {
        let Some(f) = &self.families else {
            return Some(route);
        };

        if f.histories.size() == 0 {
            return None;
        }

        let (template, lane) = f.routes.locate(route);

        let range = f.histories.range(template);

        (!range.is_empty()).then_some(range.start + lane)
    }

    pub fn history_route(&self, slot: usize) -> usize {
        let Some(f) = &self.families else {
            return slot;
        };

        let (template, lane) = f.histories.locate(slot);

        f.routes.slot(template, lane)
    }

    pub fn state_len(&self) -> usize {
        self.families.as_ref().map_or(self.state.len(), |f| f.states.size())
    }

    pub fn state_info(&self, id: usize) -> (usize, &State, Value) {
        if let Some(f) = &self.families {
            let (template, lane) = f.states.locate(id);

            let s = &self.state[template];

            let initial = f.initial.get(&template).map_or_else(
                || match s.initial {
                    Value::Account(i) => Value::Account(f.accounts.slot(i, lane)),
                    v => v,
                },
                |col| col[lane],
            );

            return (f.actors.slot(s.owner, lane), s, initial);
        }

        let s = &self.state[id];

        (s.owner, s, s.initial)
    }

    pub fn actor_info(&self, id: usize) -> (&str, Option<u64>) {
        if let Some(f) = &self.families {
            let (template, lane) = f.actors.locate(id);

            return (&self.actors[template], f.domains.get(&template).map(|d| d.key(lane)));
        }

        (&self.actors[id], None)
    }

    pub fn actor_name(&self, id: usize) -> Cow<'_, str> {
        let (name, key) = self.actor_info(id);

        match key {
            Some(k) => format!("{name}[{k}]").into(),
            None => name.into(),
        }
    }

    pub fn route_name(&self, id: usize) -> Cow<'_, str> {
        let r = self.route(id);

        if self.families.is_some()
            && let Some(key) = self.actor_info(r.recipient).1.or_else(|| self.actor_info(r.source).1)
        {
            return format!("{}[{key}]", r.name).into();
        }

        r.body.name.as_str().into()
    }
}

#[cfg(all(test, target_pointer_width = "64"))]
mod tests {
    use super::Axis;

    #[test]
    fn large_family_offsets_round_trip_without_expanding_members() {
        let wide = u32::MAX as usize + 1;
        let axis = Axis::new([1, wide, 3].into_iter()).unwrap();

        assert_eq!(axis.locate(wide), (1, wide - 1));
        assert_eq!(axis.slot(2, 1), wide + 2);
        assert_eq!(axis.locate(wide + 2), (2, 1));
        assert_eq!(axis.size(), wide + 4);
        assert!(Axis::new([usize::MAX, 1].into_iter()).is_none());
    }
}

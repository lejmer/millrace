use super::*;
use crate::routine::{args, sampling};
use millrace_model_ir::dynamics::ProcessLaw;

impl<'a> Body<'a, '_> {
    pub(super) fn sample(
        &mut self,
        n: Node<'a>,
        ty: T,
        members: &mut MemberScope,
        h: &mut HandlerIr,
        guard: Option<usize>,
    ) -> Checked<()> {
        let sample = sampling::Site {
            world: self.world,
            scope: self.scope,
            members,
            ir: self.ir,
            groups: &mut self.groups,
        }
        .bind(n, &ty)?;

        if sample.shared.is_some()
            && h.minute.is_none()
            && !matches!(
                h.clock,
                Some(TriggerIr::Periodic { .. } | TriggerIr::Process { shared: Some(_), .. })
            )
        {
            return Err(issue(n, E::Inaccessible));
        }

        members.insert(sample.name.clone(), (sample.entry, ty));

        h.entries.push(HandlerDemandIr {
            entry: sample.entry,
            guard,
            kind: DemandKind::Sampler {
                name: sample.name,
                shared: sample.shared,
                inputs: sample.inputs,
            },
        });

        Ok(())
    }

    pub(super) fn process(&mut self, n: Node<'a>, members: &mut MemberScope, h: &mut HandlerIr) -> Checked<()> {
        let mut paths = n.parts().filter(|p| p.kind() == K::Path).map(path);
        let kind = paths.next().ok_or_else(|| issue(n, E::Missing))?;
        let shared = paths.next();

        if shared.as_ref().is_some_and(|g| g.contains('.')) {
            return Err(issue(n, E::Unknown));
        }

        let mut supplied = Map::new();

        for arg in args(n.child(K::Arguments).ok_or_else(|| issue(n, E::Missing))?) {
            if supplied.insert(name(arg)?, arg).is_some() {
                return Err(issue(arg, E::Duplicate));
            }
        }

        let law = match kind.as_str() {
            "Replay" if shared.is_none() => ProcessLaw::Replay,
            "Intensity" | "Renewal" => {
                let arg = supplied.remove("rate").ok_or_else(|| issue(n, E::Missing))?;
                let rate = self.expression(arg, Some(&T::rate()), members)?;

                if kind == "Renewal" {
                    ProcessLaw::Renewal { rate }
                } else {
                    ProcessLaw::Intensity { rate }
                }
            }
            _ => return Err(issue(n, E::Unknown)),
        };

        if !supplied.is_empty() {
            return Err(issue(n, E::InvalidCall));
        }

        h.clock = Some(TriggerIr::Process { name: name(n)?.into(), law, shared });

        Ok(())
    }
}

use super::*;
use crate::routine::{args, sampling};
use millrace_model_ir::{
    dynamics::ProcessLaw,
    economy::{CreationLaw, SampleIr, SampleTransform},
};

impl<'a> Body<'a, '_> {
    fn mark(
        &mut self,
        site: Node<'a>,
        ty: T,
        sample: SampleIr,
        members: &mut MemberScope,
        h: &mut HandlerIr,
        guard: Option<usize>,
    ) -> Checked<()> {
        if guard.is_none() {
            millrace_type_checker::dynamics::clocks::check_sample_literals(self.ir, &sample)?;
        }

        let SampleIr { name, shared, transform, .. } = sample;
        let key = name.clone();

        let (entry, kind) = match transform {
            SampleTransform::Function { entry, inputs } => (entry, DemandKind::Sampler { name, shared, inputs }),
            SampleTransform::Builtin { law, arguments } => {
                let port = self.ir.ports.len();

                self.ir.ports.push(ty.clone());

                let mut b = Builder::definition(self.world, self.scope, members, "<mark>");
                let v = b.emit(site, ty.clone(), Op::Port(port));

                b.f.result = ty.clone();
                b.push(site, Action::Return(v));

                let entry = self.ir.entries.len();

                self.ir.entries.push(b.f);

                (entry, DemandKind::Mark { port, name, shared, law, arguments })
            }
        };

        members.insert(key, (entry, ty));
        h.entries.push(HandlerDemandIr { entry, guard, kind });

        Ok(())
    }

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

        self.mark(n, ty, sample, members, h, guard)
    }

    pub(super) fn process(
        &mut self,
        n: Node<'a>,
        handler: Node<'a>,
        members: &mut MemberScope,
        h: &mut HandlerIr,
    ) -> Checked<()> {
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
            "Intensity" | "CompoundPoisson" | "Renewal" => {
                let arg = supplied.remove("rate").ok_or_else(|| issue(n, E::Missing))?;
                let rate = self.expression(arg, Some(&T::rate()), members)?;

                if kind == "CompoundPoisson" {
                    let p = supplied.remove("high_probability").ok_or_else(|| issue(n, E::Missing))?;
                    let probability = self.expression(p, Some(&T::number(millrace_symbols::Domain::Real)), members)?;

                    if let Some(key) = &shared {
                        sampling::couple(&mut self.groups, key, vec![(String::new(), false)], n)?;
                    }

                    let mark = SampleIr {
                        name: format!("{}.high", name(handler)?),
                        shared: shared.clone(),
                        transform: SampleTransform::Builtin {
                            law: CreationLaw::Bernoulli,
                            arguments: vec![probability],
                        },
                        site: p.significant_span(),
                    };

                    self.mark(p, T::Bool, mark, members, h, None)?;
                }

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

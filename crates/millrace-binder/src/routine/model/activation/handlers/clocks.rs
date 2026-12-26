use super::*;
use crate::routine::args;
use millrace_model_ir::{
    dynamics::ProcessLaw,
    economy::{CreationLaw, SampleIr},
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
    ) {
        let port = self.ir.ports.len();

        self.ir.ports.push(ty.clone());

        let mut b = Builder::definition(self.world, self.scope, members, "<mark>");
        let v = b.emit(site, ty.clone(), Op::Port(port));

        b.f.result = ty.clone();
        b.push(site, Action::Return(v));

        let id = self.ir.entries.len();

        self.ir.entries.push(b.f);
        members.insert(sample.name.clone(), (id, ty));

        h.entries.push(HandlerDemandIr {
            entry: id,
            guard,
            kind: DemandKind::Mark { port, sample },
        });
    }

    pub(super) fn sample(
        &mut self,
        n: Node<'a>,
        ty: T,
        members: &mut MemberScope,
        h: &mut HandlerIr,
        guard: Option<usize>,
    ) -> Checked<()> {
        let (law, shared, params) = super::super::super::creation::sample_signature(n, ty.clone(), &mut self.groups)?;

        if shared.is_some()
            && h.minute.is_none()
            && !matches!(
                h.clock,
                Some(TriggerIr::Periodic { .. } | TriggerIr::Process { shared: Some(_), .. })
            )
        {
            return Err(issue(n, E::Inaccessible));
        }

        let arguments = params
            .into_iter()
            .map(|(arg, t)| self.expression(arg, Some(&t), members))
            .collect::<Checked<_>>()?;

        let sample = SampleIr {
            name: name(n)?.into(),
            shared,
            law,
            arguments,
            site: n.significant_span(),
        };

        self.mark(n, ty, sample, members, h, guard);

        Ok(())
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

                    if let Some(key) = &shared
                        && self.groups.insert(key.clone(), false) == Some(true)
                    {
                        return Err(issue(n, E::InvalidCall));
                    }

                    let mark = SampleIr {
                        name: format!("{}.high", name(handler)?),
                        shared: shared.clone(),
                        law: CreationLaw::Bernoulli,
                        arguments: vec![probability],
                        site: p.significant_span(),
                    };

                    self.mark(p, T::Bool, mark, members, h, None);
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

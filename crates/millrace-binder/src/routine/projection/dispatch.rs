//! Resolve higher-order interpretations while the program arena is mutable.
//! A partial binding captures ordinary values. Lift those values on demand
//! and keep the open parameters in the transformed domain.
use super::*;
use millrace_symbols::Inputs;
use millrace_type_checker::routine::interpretation::OperationKey;
use std::sync::Arc;

pub(super) struct Request {
    pub rules: mapping::Rules,
    pub inputs: Inputs,
    pub result: T,
}

impl Request {
    pub fn link(
        &self,
        index: usize,
        ir: &mut Routines,
        base: usize,
        candidates: impl Iterator<Item = usize>,
        coordinates: &Map<usize, usize>,
    ) -> Checked<()> {
        let mut table = vec![];

        for src in candidates {
            let f = &ir.entries[src];

            if f.result != self.result || !self.inputs.iter().all(|p| f.parameters.contains(p)) {
                continue;
            }

            if table.len() >= 1024 {
                return Err(Issue::new(self.rules.site, E::ResourceLimit));
            }

            let dst = ir.entries.len();
            let original = f.parameters.clone();

            ir.entries.push(f.clone());
            self.rules.specialize(ir, base, src, dst, coordinates)?;

            let target = if self.inputs.len() == original.len() {
                dst
            } else {
                self.adapter(ir, base, dst, original)?
            };

            table.push((src, target));
        }

        let table: Arc<[(usize, usize)]> = table.into();
        let mut used = false;

        for f in &mut ir.entries {
            inputs::visit(&mut f.body, &mut |s| {
                if let Action::Set(_, Op::Interpret { targets, .. }) = &mut s.action
                    && targets.as_ref() == [(index, usize::MAX)]
                {
                    *targets = table.clone();
                    used = true;
                }

                Ok(())
            })
            .map_err(|at| Issue::new(at, E::TypeMismatch))?;
        }

        // A separately checked function has no callers yet. At model
        // preparation every abstract receiver must have a concrete target.
        if used && table.is_empty() && base > 0 {
            return Err(Issue::new(self.rules.site, E::MissingInterpretation));
        }

        Ok(())
    }

    fn adapter(&self, ir: &mut Routines, base: usize, target: usize, original: Inputs) -> Checked<usize> {
        let site = self.rules.site;
        let f = &ir.entries[target];

        let parameters: Inputs = original
            .iter()
            .zip(f.parameters.iter())
            .map(|(before, after)| {
                if self.inputs.contains(before) {
                    after.clone()
                } else {
                    before.clone()
                }
            })
            .collect();

        let mut slots: Vec<_> = parameters.iter().map(|p| p.1.clone()).collect();
        let mut arguments = vec![];
        let mut body = vec![];

        for (i, p) in parameters.iter().enumerate() {
            let dest = &f.parameters[i].1;

            if p.1 == *dest {
                arguments.push(i);
                continue;
            }

            let lift = self
                .rules
                .mapping
                .handlers
                .iter()
                .find(|h| h.operation == OperationKey::Constant && h.accepts(std::iter::once(&p.1), dest))
                .ok_or_else(|| Issue::new(site, E::MissingInterpretation))?;

            let callee = slots.len();

            slots.push(lift.signature.clone());

            body.push(Statement {
                site,
                action: Action::Set(callee, Op::Literal(V::Callable(base + lift.entry))),
            });

            let value = slots.len();

            slots.push(dest.clone());

            body.push(Statement {
                site,
                action: Action::Set(value, Op::Call { callee, arguments: Box::new([i]) }),
            });

            arguments.push(value);
        }

        let callee = slots.len();

        slots.push(T::Callable(f.parameters.clone(), f.result.clone().into()));

        body.push(Statement {
            site,
            action: Action::Set(callee, Op::Literal(V::Callable(target))),
        });

        let value = slots.len();

        slots.push(f.result.clone());

        body.push(Statement {
            site,
            action: Action::Set(value, Op::Call { callee, arguments: arguments.into() }),
        });

        body.push(Statement { site, action: Action::Return(value) });

        let id = ir.entries.len();

        ir.entries.push(Routine {
            callable: true,
            name: "<bound projection>".into(),
            parameters,
            slots,
            result: f.result.clone(),
            body,
        });

        Ok(id)
    }
}

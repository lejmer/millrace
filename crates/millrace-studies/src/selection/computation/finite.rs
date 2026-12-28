//! Explore only coordinates actually requested on a path. Unused random
//! variables integrate to one. Restart a probe with the next coordinate
//! fixed, preserving guards, contracts and repeated uses of a shared draw.
use super::*;
use millrace_numerics::{Number, Rational};
use millrace_symbols::clocks::Primitive;

struct Branch {
    ports: Vec<usize>,
    value: i64,
    high: i64,
    parent: Rational,
}

impl Worker<'_> {
    pub(in crate::selection) fn fold_finite<A>(
        &mut self,
        inputs: &BTreeMap<InputId, Data>,
        mut budget: usize,
        mut acc: A,
        mut add: impl FnMut(&mut A, &[Data], Rational) -> Result<(), Issue>,
    ) -> Result<A, Issue> {
        self.bind(|id| inputs.get(&id).cloned())?;

        let p = self.prepared.program;
        let mut ports = self.ports.clone();
        let mut stack: Vec<Branch> = vec![];
        let mut weight = Rational::ONE;
        let limit = || Issue::new(p.site, E::ResourceLimit);
        let mut values = Vec::with_capacity(self.entries.len());

        loop {
            budget = budget.checked_sub(1).ok_or_else(limit)?;

            match self.machine.activate_into(&self.entries, &ports, &mut values) {
                Ok(()) => {
                    let start = values.len() - 1 - p.roots.len();

                    add(&mut acc, &values[start..start + p.roots.len()], weight)?;
                }
                Err(f) if matches!(f.cause, Cause::MissingPort(_)) => {
                    let Cause::MissingPort(index) = f.cause else {
                        unreachable!()
                    };

                    let Some(draw) = p.draws.iter().find(|d| d.port == index) else {
                        return Err(failure(f, p.site, false));
                    };

                    let unsupported = || Issue::new(f.site.unwrap_or(p.site), E::Unsupported);

                    let Primitive::Integer(low, high) = draw.primitive else {
                        return Err(unsupported());
                    };

                    let count = high.checked_sub(low).and_then(|n| n.checked_add(1)).ok_or_else(limit)?;

                    if count <= 0 || count as u64 > budget as u64 {
                        return Err(limit());
                    }

                    let mut group = vec![];

                    for d in &p.draws {
                        if (d.site, d.shared) == (draw.site, draw.shared) {
                            if !matches!(d.primitive,Primitive::Integer(a,b) if (a,b)==(low,high)) {
                                return Err(unsupported());
                            }

                            ports[d.port] = Some(Data::Num(Number::Int(low)));
                            group.push(d.port);
                        }
                    }

                    stack.push(Branch { ports: group, value: low, high, parent: weight });
                    weight = weight.checked_div(count.into()).map_err(|_| limit())?;
                    continue;
                }
                Err(f) => return Err(failure(f, p.site, false)),
            }

            loop {
                let Some(branch) = stack.last_mut() else {
                    return Ok(acc);
                };

                if branch.value < branch.high {
                    branch.value += 1;

                    for &i in &branch.ports {
                        ports[i] = Some(Data::Num(Number::Int(branch.value)))
                    }

                    break;
                }

                let branch = stack.pop().unwrap();

                for i in branch.ports {
                    ports[i] = None
                }

                weight = branch.parent;
            }
        }
    }
}

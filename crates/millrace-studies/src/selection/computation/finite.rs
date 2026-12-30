//! Explore only coordinates actually requested on a path. Unused random
//! variables integrate to one. Restart a probe with the next coordinate
//! fixed, preserving guards, contracts and repeated uses of a shared draw.
use super::*;
use millrace_numerics::{Number, Rational};
use millrace_symbols::clocks::Primitive;

struct Branch {
    coordinate: usize,
    low: i64,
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

        // Index shared coordinates once. Each path fixes a coordinate's
        // support on first demand, including for parameter-dependent bounds.
        let mut coordinates = BTreeMap::new();
        let mut ports = vec![None; self.ports.len()];

        for draw in &p.draws {
            let next = coordinates.len();
            let coordinate = *coordinates.entry((draw.site, draw.shared)).or_insert(next);

            ports[draw.port] = Some((coordinate, draw.source));
        }

        let mut active: Vec<Option<usize>> = vec![None; coordinates.len()];
        let mut stack: Vec<Branch> = vec![];
        let mut weight = Rational::ONE;
        let limit = || Issue::new(p.site, E::ResourceLimit);
        let mut values = Vec::with_capacity(self.entries.len());

        loop {
            budget = budget.checked_sub(1).ok_or_else(limit)?;

            let interval = std::cell::Cell::new(None);

            let read = |i: usize, bounds| {
                let Some((coordinate, source)) = *ports.get(i)? else {
                    return self.ports[i].clone();
                };

                let Some(Primitive::Integer(low, high)) = source.resolve(bounds) else {
                    return None;
                };

                let Some(index) = active[coordinate] else {
                    interval.set(Some((coordinate, low, high)));

                    return None;
                };

                let branch = &stack[index];

                // Different supports can share a random stream at runtime,
                // but cannot be enumerated as a single equiprobable integer.
                ((low, high) == (branch.low, branch.high)).then_some(Data::Num(Number::Int(branch.value)))
            };

            match self.machine.activate_with(&self.entries, &read, &mut values) {
                Ok(()) => {
                    let start = values.len() - 1 - p.roots.len();

                    add(&mut acc, &values[start..start + p.roots.len()], weight)?;
                }
                Err(f) if matches!(f.cause, Cause::MissingPort(_)) => {
                    let Cause::MissingPort(index) = f.cause else {
                        unreachable!()
                    };

                    let Some((coordinate, low, high)) = interval.get() else {
                        if ports.get(index).is_some_and(Option::is_some) {
                            return Err(Issue::new(f.site.unwrap_or(p.site), E::Unsupported));
                        }

                        return Err(failure(f, p.site, false));
                    };

                    let count = high.checked_sub(low).and_then(|n| n.checked_add(1)).ok_or_else(limit)?;

                    if count <= 0 || count as u64 > budget as u64 {
                        return Err(limit());
                    }

                    active[coordinate] = Some(stack.len());
                    stack.push(Branch { coordinate, low, value: low, high, parent: weight });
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

                    break;
                }

                let branch = stack.pop().unwrap();

                active[branch.coordinate] = None;
                weight = branch.parent;
            }
        }
    }
}

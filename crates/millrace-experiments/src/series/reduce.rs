use super::{Error, Fault, Kind, Run, Sample, Source, Stream, Value};

fn cumulative(run: &Run<'_>, source: Source) -> i64 {
    let registers = || run.market().registers.as_ref().expect("checked institutional request");

    match source {
        Source::Sales(i) | Source::Sold(i) => registers().production[i as usize].sold,
        Source::Traded(i) | Source::Volume(i) => registers().volume[i as usize],
        _ => 0,
    }
}

impl Stream<'_> {
    pub(super) fn baselines(&mut self, run: &Run<'_>) {
        for (r, acc) in self.plan.ir.requests.iter().zip(&mut self.accumulators) {
            acc.baseline = cumulative(run, r.source);
        }
    }

    pub(super) fn close<E>(
        &mut self,
        run: &Run<'_>,
        frontier: u64,
        emit: &mut impl FnMut(Sample) -> Result<(), E>,
    ) -> Result<(), Error<E>> {
        let origin = run.plan().start;
        let width = self.plan.ir.period;
        let end = ((frontier - origin) / width).min(self.until);

        self.coverage.covered_until = frontier;

        while self.coverage.next < end {
            let period = self.coverage.next;
            let start = origin + period * width;
            let requests = self.selection.map_or(0..self.plan.kinds.len(), |i| i..i + 1);

            for request in requests {
                let sample = Sample {
                    request,
                    period,
                    start,
                    close: start + width - 1,
                    ordinal: 0,
                    actor: None,
                    member: None,
                    value: None,
                    frequency: None,
                    witness: None,
                };

                self.sample(run, sample, emit)?;
            }

            self.coverage.next += 1;

            if self.summary && self.coverage.next < end {
                self.coverage.next = end - 1;
            }
        }

        Ok(())
    }

    fn sample<E>(
        &mut self,
        run: &Run<'_>,
        mut row: Sample,
        emit: &mut impl FnMut(Sample) -> Result<(), E>,
    ) -> Result<(), Error<E>> {
        use Source::*;

        let i = row.request;
        let source = self.plan.ir.requests[i].source;

        if self.summary
            && matches!(
                source,
                StateMembers { .. } | Members { .. } | Distribution { .. } | ActiveDistribution { .. }
            )
        {
            return Ok(());
        }

        let kind = self.plan.kinds[i];
        let registers = || run.market().registers.as_ref().expect("checked institutional request");

        let amount = |minor| match kind {
            Kind::Money(unit) => Value::Money { unit, minor },
            Kind::Shares(asset) => Value::Shares { asset, units: minor },
            Kind::Int => Value::Int(minor),
            _ => unreachable!(),
        };

        let acc = &mut self.accumulators[i];
        let mut send = |s| emit(s).map_err(Error::Sink);

        row.value = match source {
            Balance(a) => Some(amount(run.balances()[a as usize])),
            State(s) => Some(run.state()[s as usize]),
            Supply(a) => Some(amount(run.resources().supply[a as usize])),
            Position(a) => Some(amount(run.resources().positions[a as usize].units)),
            Principal(d) => Some(amount(registers().lines[d as usize].outstanding)),
            Sold(_) | Volume(_) => Some(amount(cumulative(run, source))),
            Sales(_) | Traded(_) => {
                let value = cumulative(run, source);
                let delta = value.checked_sub(acc.baseline).ok_or(Fault::Balance)?;

                acc.baseline = value;

                Some(amount(delta))
            }
            Traffic(_) | Accepted(_) | Rejected(_) | Amount(_) | Quantity(_) | Paid(_) | Received(_) | Refusals(_)
            | Deliveries(_) => {
                let total = std::mem::take(&mut acc.total);

                Some(amount(i64::try_from(total).map_err(|_| Fault::Balance)?))
            }
            Observation { route, .. } => {
                let ttl = run.plan().route(route).validity;
                let ambiguous = std::mem::take(&mut acc.ambiguous);

                if let Some((v, w)) = acc.reading.take() {
                    if ttl.is_some_and(|n| row.close - w.visible.tick >= n) {
                        if !ambiguous {
                            row.witness = Some(w);
                        }

                        None
                    } else if ambiguous {
                        return Err(Fault::Ordering.into());
                    } else {
                        row.witness = Some(w);

                        Some(v)
                    }
                } else {
                    None
                }
            }
            StateMembers { template } => {
                let p = run.plan();
                let f = p.families.as_ref().ok_or(Fault::Missing)?;
                let owner = p.state[template as usize].owner;

                for (lane, slot) in f.states.range(template).enumerate() {
                    let actor = f.actors.slot(owner, lane as u32);

                    row.ordinal = lane as u64;
                    row.actor = Some(actor);
                    row.member = p.actor_info(actor).1;
                    row.value = Some(run.state()[slot as usize]);
                    send(row)?;
                }

                return Ok(());
            }
            Members { first, count } => {
                for id in first..first + count {
                    let owner = run.plan().accounts[id as usize].owner;

                    row.ordinal = u64::from(id - first);
                    row.actor = Some(owner);
                    row.member = run.plan().actor_info(owner).1;
                    row.value = Some(amount(run.balances()[id as usize]));
                    send(row)?;
                }

                return Ok(());
            }
            Distribution { first, count } | ActiveDistribution { first, count } => {
                // The only writers of committed balances and mandate activity
                // are successful payments and market operations.
                if self.cached != Some(i) {
                    self.scratch.clear();

                    for id in first..first + count {
                        let a = if matches!(source, ActiveDistribution { .. }) {
                            if !registers().members[id as usize].active {
                                continue;
                            }

                            run.plan().market.institutions.mandates[id as usize].account
                        } else {
                            id
                        };

                        self.scratch.push(run.balances()[a as usize]);
                    }

                    self.scratch.sort_unstable();
                    self.cached = Some(i);
                }

                if self.scratch.is_empty() {
                    row.frequency = Some(0);

                    return send(row);
                }

                for (ordinal, group) in self.scratch.chunk_by(|a, b| a == b).enumerate() {
                    row.ordinal = ordinal as u64;
                    row.frequency = Some(group.len() as u64);
                    row.value = Some(amount(group[0]));
                    send(row)?;
                }

                return Ok(());
            }
        };

        send(row)
    }
}

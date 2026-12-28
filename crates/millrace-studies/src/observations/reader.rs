//! A procedure receives a restricted view. It can narrow the window
//! or cutoff further but cannot change the authorised observer or entity.
use millrace_core::ColumnId;
use millrace_data::{Access, Fact, Observation, Snapshot, Time};
use millrace_expression_ir::routine::{Cursor, Data, View};
use millrace_model_ir::data::{Role, Source};
use millrace_numerics::{Number, Rational};
use millrace_symbols::{ScalarValue, Type};
use millrace_vm::procedure::{Cause, Observations, Seek};

pub struct Reader<'a> {
    snapshot: &'a Snapshot,
    access: &'a dyn Access,
    entity: u64,
    tick: Rational,
    decision: Time,
    grant: View,
    fields: Vec<(ColumnId, &'a Type)>,
    pub reads: Vec<(Fact, Time)>,
    hint: millrace_data::ScanHint,
}

impl<'a> Reader<'a> {
    pub fn new(
        source: &'a Source,
        snapshot: &'a Snapshot,
        access: &'a dyn Access,
        entity: u64,
        tick: Rational,
        decision: Time,
    ) -> Result<Self, Cause> {
        if tick.numerator() <= 0 {
            return Err(Cause::Invalid);
        }

        let cutoff = Rational::from(i64::try_from(decision.tick).map_err(|_| Cause::Invalid)?)
            .checked_mul(tick)
            .map_err(|_| Cause::Invalid)?;

        let grant = View::new(source.view_schema(), 0, cutoff);
        let mut fields = Vec::new();

        for field in &source.columns {
            if let Role::Value(id) = field.role {
                let ty = match &field.ty {
                    Type::Nullable(inner) => inner.as_ref(),
                    t => t,
                };

                if id.0 != fields.len() as u64 || snapshot.ty(id) != Ok(ty) {
                    return Err(Cause::Invalid);
                }

                fields.push((id, &field.ty));
            }
        }

        Ok(Self {
            snapshot,
            access,
            entity,
            tick,
            decision,
            grant,
            fields,
            reads: Vec::new(),
            hint: Default::default(),
        })
    }

    pub fn restrict(mut self, start: Rational, end: Rational) -> Option<Self> {
        self.grant = self.grant.window(start, end)?;

        Some(self)
    }

    pub fn argument(&self) -> Data {
        Data::View(self.grant.clone().into())
    }

    // Compare exact instants on an arbitrary tick grid. Products of
    // two signed 64 bit components always fit within i128.
    fn index(&self, instant: Rational, ceil: bool) -> i128 {
        let n = i128::from(instant.numerator()) * i128::from(self.tick.denominator());
        let d = i128::from(instant.denominator()) * i128::from(self.tick.numerator());

        if ceil {
            -(-n).div_euclid(d)
        } else {
            n.div_euclid(d)
        }
    }
}

impl Observations for Reader<'_> {
    fn select(&mut self, view: &View, cutoff: Option<Rational>, work: &mut usize) -> Result<Option<Data>, Cause> {
        Ok(self.read(view, cutoff, work, None)?.map(|(_, data)| data))
    }

    fn advance(&mut self, view: &View, request: Seek, work: &mut usize) -> Result<Option<Cursor>, Cause> {
        let Some((row, payload)) = self.read(view, None, work, Some(request))? else {
            return Ok(None);
        };

        let fact = row.fact();

        let instant = |tick| {
            Rational::from(i64::try_from(tick).map_err(|_| Cause::Invalid)?)
                .checked_mul(self.tick)
                .map_err(|_| Cause::Invalid)
        };

        Ok(Some(Cursor {
            key: (fact.key.event, fact.key.sequence),
            event: instant(fact.key.event)?,
            available: instant(row.available().tick)?,
            revision: fact.revision,
            payload,
        }))
    }
}

impl<'a> Reader<'a> {
    fn read(
        &mut self,
        view: &View,
        cutoff: Option<Rational>,
        work: &mut usize,
        request: Option<Seek>,
    ) -> Result<Option<(Observation<'a>, Data)>, Cause> {
        if view.source() != self.grant.source() || view.original() != self.grant.original() {
            return Err(Cause::Invalid);
        }

        let at = self.index(view.decision().min(self.grant.decision()), false);

        if at < 0 {
            return Ok(None);
        }

        let decision = self.decision.min(Time::new(at as u64, u32::MAX));
        let mut first = 0;
        let mut last = cutoff.map_or(u64::MAX as i128, |q| self.index(q, false)).min(u64::MAX as i128);

        for (start, end) in [view.bounds(), self.grant.bounds()] {
            if let Some(q) = start {
                first = first.max(self.index(q, true));
            }

            if let Some(q) = end {
                last = last.min(self.index(q, true) - 1);
            }
        }

        if last < first {
            return Ok(None);
        }

        let rows = self.snapshot.view(decision, self.access);

        let candidate = match request {
            Some(Seek::Exact { event, sequence }) => {
                let tick = self.index(event, false);

                if tick < first || tick > last || tick != self.index(event, true) {
                    return Ok(None);
                }

                rows.exact_bounded(millrace_data::Key { entity: self.entity, event: tick as u64, sequence }, work)
            }
            Some(Seek::Version) => rows.next_version(
                self.entity,
                first as u64,
                last as u64,
                view.cursor().map(|pos| (pos.key, pos.revision)),
                &mut self.hint,
                work,
            ),
            Some(Seek::Next) => rows.next_bounded(
                self.entity,
                first as u64,
                last as u64,
                view.cursor().map(|pos| pos.key),
                &mut self.hint,
                work,
            ),
            None => rows.asof_bounded(self.entity, first as u64, last as u64, None, work),
        };

        let Some(row) = candidate.map_err(|_| Cause::Limit)? else {
            return Ok(None);
        };

        *work = work.checked_sub(self.fields.len()).ok_or(Cause::Limit)?;

        let fields = self
            .fields
            .iter()
            .map(|&(id, t)| decode(row, id, t))
            .collect::<Result<Vec<_>, _>>()?;

        self.reads.push((row.fact(), row.available()));

        Ok(Some((row, Data::Record(fields.into()))))
    }
}

pub(crate) fn decode(row: Observation<'_>, id: ColumnId, t: &Type) -> Result<Data, Cause> {
    let inner = match t {
        Type::Nullable(inner) => inner.as_ref(),
        ty => ty,
    };

    let value = if matches!(inner, Type::Enum(_)) {
        row.variant(id, inner)
            .map_err(|_| Cause::Invalid)?
            .map(|v| Data::Variant(v.clone().into()))
    } else {
        match row.value(id, inner).map_err(|_| Cause::Invalid)? {
            Some(ScalarValue::Boolean(v)) => Some(Data::Bool(v)),
            Some(ScalarValue::Integer(v)) => Some(Data::Num(Number::Int(v))),
            Some(ScalarValue::Ratio { numerator, denominator }) => {
                let q = Rational::new(numerator, denominator).map_err(|_| Cause::Invalid)?;

                Some(Data::Num(Number::Ratio(q)))
            }
            None => None,
        }
    };

    value
        .or_else(|| matches!(t, Type::Nullable(_)).then_some(Data::Absent))
        .ok_or(Cause::Contract)
}

//! A synchronized strip of piecewise constant forward rates. Nodes
//! are identified by their absolute endpoint and observed as one slice.
use super::{Access, Cancellation, ColumnId, Domain, Error, Fact, Purpose, Sample, ScalarValue, Snapshot, Time, Type};

#[derive(Clone, Copy, Debug)]
pub struct Segment {
    pub fact: Fact,
    pub available: Time,
    pub start: u64,
    pub end: u64,
    pub basis_points: i64,
    area: i128,
}

#[derive(Clone, Debug)]
pub struct Curve {
    sample: Sample,
    pub fingerprint: [u8; 32],
    segments: Vec<Segment>,
}

impl Curve {
    pub fn prepare(
        snapshot: &Snapshot,
        access: &dyn Access,
        sample: Sample,
        fields: [ColumnId; 3],
        limit: usize,
        stop: &dyn Cancellation,
    ) -> Result<Self, Error> {
        let [start, end, rate] = fields;

        let integer = Type::number(Domain::Int);

        if sample.purpose != Purpose::Training
            || sample.window.start.checked_add(1) != Some(sample.window.end)
            || sample.window.start != sample.known_at.tick
            || sample.tick_seconds.numerator() <= 0
            || start == end
            || start == rate
            || snapshot.ty(start)? != &integer
            || end == rate
            || snapshot.ty(end)? != &integer
            || snapshot.ty(rate)? != &integer
        {
            return Err(Error::Alignment);
        }

        let mut segments = Vec::new();
        let view = snapshot.view(sample.known_at, access);

        for row in view.window(sample.entity, sample.window.start, sample.window.end)? {
            if stop.cancelled() {
                return Err(Error::Cancelled);
            }

            if segments.len() >= limit {
                return Err(Error::Limit);
            }

            let fact = row.fact();

            let read = |id| match row.value(id, &integer)? {
                Some(ScalarValue::Integer(value)) => Ok(value),
                _ => Err(Error::Invalid(fact.key)),
            };

            segments.push(Segment {
                fact,
                available: row.available(),
                start: u64::try_from(read(start)?).map_err(|_| Error::Invalid(fact.key))?,
                end: u64::try_from(read(end)?).map_err(|_| Error::Invalid(fact.key))?,
                basis_points: read(rate)?,
                area: 0,
            });
        }

        if segments.is_empty() {
            return Err(Error::Alignment);
        }

        segments.sort_unstable_by_key(|s| s.end);

        let mut previous = sample.known_at.tick;
        let mut area = 0;

        for segment in &mut segments {
            if segment.start != previous || segment.end <= previous {
                return Err(Error::Invalid(segment.fact.key));
            }

            // Absolute endpoints fit i64. The sum of lengths is at most
            // i64::MAX, so the exact signed integral fits i128.
            area += i128::from(segment.end - previous) * i128::from(segment.basis_points);
            segment.area = area;
            previous = segment.end;
        }

        Ok(Self {
            sample,
            fingerprint: snapshot.fingerprint(),
            segments,
        })
    }

    pub fn sample(&self) -> &Sample {
        &self.sample
    }

    pub fn segments(&self) -> &[Segment] {
        &self.segments
    }

    /// The continuous zero rate through expiry. No extrapolation.
    pub fn rate(&self, expiry: u64) -> Result<f64, Error> {
        if expiry <= self.sample.known_at.tick {
            return Err(Error::Alignment);
        }

        let index = self.segments.partition_point(|s| s.end < expiry);
        let last = self.segments.get(index).ok_or(Error::Alignment)?;
        let area = last.area - i128::from(last.end - expiry) * i128::from(last.basis_points);

        Ok(area as f64 / ((expiry - self.sample.known_at.tick) as f64 * 10_000.))
    }
}

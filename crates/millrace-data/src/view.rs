use crate::{Error, Fact, Key, Snapshot, Source, Time};
use millrace_core::ColumnId;
use millrace_symbols::{ScalarValue, Type};

/// Immutable delivery evidence for a particular observer. None withholds
/// the row. The source availability remains an unconditional lower bound.
pub trait Access {
    fn delivery(&self, source: Source, fact: Fact) -> Option<Time>;
}

impl<F: Fn(Source, Fact) -> Option<Time>> Access for F {
    fn delivery(&self, source: Source, fact: Fact) -> Option<Time> {
        self(source, fact)
    }
}

/// Private acceleration state only. The caller's logical key and view
/// remain authoritative, even after branching or switching snapshots.
#[derive(Default)]
pub struct ScanHint(usize);

#[derive(Clone, Copy)]
pub struct View<'a> {
    snapshot: &'a Snapshot,
    cutoff: Time,
    access: &'a dyn Access,
}

#[derive(Clone, Copy)]
pub struct Observation<'a> {
    snapshot: &'a Snapshot,
    index: usize,
    available: Time,
}

impl<'a> Observation<'a> {
    pub fn source(&self) -> Source {
        self.snapshot.source
    }

    pub fn fact(&self) -> Fact {
        self.snapshot.facts[self.index]
    }

    /// Obtained only through a permitted observation. A future roster
    /// change cannot alter this identity or reveal any other members.
    pub fn member(&self) -> Option<crate::Member> {
        Some(crate::Member {
            namespace: self.snapshot.namespace?,
            stable: self.fact().key.entity,
        })
    }

    pub fn available(&self) -> Time {
        self.available
    }

    pub fn variant(&self, column: ColumnId, expected: &Type) -> Result<Option<&'a millrace_symbols::Variant>, Error> {
        let c = self.snapshot.columns.get(&column).ok_or(Error::MissingColumn(column))?;

        let crate::Values::Category { codes, members } = &c.values else {
            return Err(Error::InvalidColumn(column));
        };

        if &c.ty != expected {
            return Err(Error::InvalidColumn(column));
        }

        Ok((!c.absent(self.index)).then(|| members[codes[self.index] as usize].as_ref()))
    }

    pub fn value(&self, column: ColumnId, expected: &Type) -> Result<Option<ScalarValue>, Error> {
        let c = self.snapshot.columns.get(&column).ok_or(Error::MissingColumn(column))?;

        if &c.ty != expected || matches!(expected, Type::Enum(_)) {
            return Err(Error::InvalidColumn(column));
        }

        Ok(c.value(self.index))
    }
}

impl<'a> View<'a> {
    pub(crate) fn new(snapshot: &'a Snapshot, cutoff: Time, access: &'a dyn Access) -> Self {
        Self { snapshot, cutoff, access }
    }

    pub fn known_at(self, cutoff: Time) -> Self {
        Self { cutoff: cutoff.min(self.cutoff), ..self }
    }

    fn visible(self, index: usize) -> Option<Observation<'a>> {
        let fact = self.snapshot.facts[index];

        if fact.available > self.cutoff {
            return None;
        }

        let available = self.access.delivery(self.snapshot.source, fact)?.max(fact.available);

        (available <= self.cutoff).then_some(Observation { snapshot: self.snapshot, index, available })
    }

    /// One latest permitted row per entity at the requested economic
    /// instant. Seek over the rest of each entity's history without
    /// allocating a roster or probing for permission outside the range.
    pub fn section(
        self,
        event: u64,
        work: &mut usize,
        stop: &dyn millrace_base::Cancellation,
        mut emit: impl FnMut(Observation<'a>) -> Result<(), Error>,
    ) -> Result<(), Error> {
        self.section_with(event, work, stop, |row, _| emit(row))
    }

    fn section_with(
        self,
        event: u64,
        work: &mut usize,
        stop: &dyn millrace_base::Cancellation,
        mut emit: impl FnMut(Observation<'a>, &mut usize) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let facts = &self.snapshot.facts;
        let mut i = 0;

        stop.check()?;

        while let Some(first) = facts.get(i) {
            stop.check()?;
            *work = work.checked_sub(1).ok_or(Error::Limit)?;

            let entity = first.key.entity;
            let end = i + facts[i..].partition_point(|f| f.key.entity == entity);
            let last = i + facts[i..end].partition_point(|f| f.key.event <= event);

            for j in (i..last).rev() {
                if (last - j).is_multiple_of(4096) {
                    stop.check()?;
                }

                *work = work.checked_sub(1).ok_or(Error::Limit)?;

                if let Some(obs) = self.visible(j) {
                    emit(obs, work)?;
                    break;
                }
            }

            i = end;
        }

        Ok(())
    }

    /// Left join from historical membership to contemporaneous observations.
    /// Both views use the earlier knowledge boundary. Missing data stays
    /// explicit so a delisted or illiquid name cannot silently disappear.
    pub fn panel(
        self,
        active: ColumnId,
        values: View<'a>,
        event: u64,
        work: &mut usize,
        stop: &dyn millrace_base::Cancellation,
        mut emit: impl FnMut(Observation<'a>, Option<Observation<'a>>) -> Result<(), Error>,
    ) -> Result<(), Error> {
        if self.snapshot.namespace.is_none() || self.snapshot.namespace != values.snapshot.namespace {
            return Err(Error::NamespaceMismatch);
        }

        if self.snapshot.ty(active)? != &Type::Bool {
            return Err(Error::InvalidColumn(active));
        }

        let cutoff = self.cutoff.min(values.cutoff);
        let values = values.known_at(cutoff);

        self.known_at(cutoff).section_with(event, work, stop, |member, remaining| {
            match member.value(active, &Type::Bool)? {
                Some(ScalarValue::Boolean(true)) => {
                    let value = values.asof_bounded(member.fact().key.entity, 0, event, None, remaining)?;

                    emit(member, value)
                }
                Some(ScalarValue::Boolean(false)) => Ok(()),
                _ => Err(Error::InvalidColumn(active)),
            }
        })
    }

    fn lower(self, entity: u64, start: u64) -> usize {
        self.snapshot
            .facts
            .partition_point(|f| (f.key.entity, f.key.event) < (entity, start))
    }

    fn resolve(self, member: crate::Member) -> Result<u64, Error> {
        if self.snapshot.namespace != Some(member.namespace) {
            return Err(Error::NamespaceMismatch);
        }

        Ok(member.stable)
    }

    pub fn asof_member(
        self,
        member: crate::Member,
        event: u64,
        max_age: Option<u64>,
    ) -> Result<Option<Observation<'a>>, Error> {
        self.asof(self.resolve(member)?, event, max_age)
    }

    pub fn window_member(
        self,
        member: crate::Member,
        start: u64,
        end: u64,
    ) -> Result<impl Iterator<Item = Observation<'a>>, Error> {
        self.window(self.resolve(member)?, start, end)
    }

    pub fn exact(self, key: Key) -> Option<Observation<'a>> {
        let mut work = usize::MAX;

        self.exact_bounded(key, &mut work).expect("a slice fits usize")
    }

    pub fn exact_bounded(self, key: Key, work: &mut usize) -> Result<Option<Observation<'a>>, Error> {
        let facts = &self.snapshot.facts;
        let end = facts.partition_point(|f| f.key <= key);

        for i in (0..end).rev().take_while(|&i| facts[i].key == key) {
            *work = work.checked_sub(1).ok_or(Error::Limit)?;

            if let Some(row) = self.visible(i) {
                return Ok(Some(row));
            }
        }

        Ok(None)
    }

    /// Stream every visible version in logical key and revision order.
    /// Always recheck the hint against the exact predecessor.
    pub fn next_version(
        self,
        entity: u64,
        start: u64,
        end: u64,
        after: Option<((u64, u64), u32)>,
        hint: &mut ScanHint,
        work: &mut usize,
    ) -> Result<Option<Observation<'a>>, Error> {
        let facts = &self.snapshot.facts;

        let first = if let Some(((event, sequence), revision)) = after.filter(|((e, _), _)| *e >= start) {
            let previous = (Key { entity, event, sequence }, revision);

            if hint.0 > 0 && facts.get(hint.0 - 1).is_some_and(|f| (f.key, f.revision) == previous) {
                hint.0
            } else {
                facts.partition_point(|f| (f.key, f.revision) <= previous)
            }
        } else {
            self.lower(entity, start)
        };

        for (i, fact) in facts.iter().enumerate().skip(first) {
            if fact.key.entity != entity || fact.key.event > end {
                break;
            }

            *work = work.checked_sub(1).ok_or(Error::Limit)?;

            if let Some(row) = self.visible(i) {
                hint.0 = i + 1;

                return Ok(Some(row));
            }
        }

        Ok(None)
    }

    /// The latest eligible event, then sequence, then revision. Checking
    /// freshness after selection prevents fallback to another vintage.
    pub fn asof(self, entity: u64, event: u64, max_age: Option<u64>) -> Result<Option<Observation<'a>>, Error> {
        self.asof_from(entity, 0, event, max_age)
    }

    /// The lower bound is inclusive. Never request delivery information
    /// for a fact outside the authorised interval.
    pub fn asof_from(
        self,
        entity: u64,
        start: u64,
        event: u64,
        max_age: Option<u64>,
    ) -> Result<Option<Observation<'a>>, Error> {
        let mut remaining = usize::MAX;

        self.asof_bounded(entity, start, event, max_age, &mut remaining)
    }

    /// Charge the caller for each candidate, including withheld versions.
    pub fn asof_bounded(
        self,
        entity: u64,
        start: u64,
        event: u64,
        max_age: Option<u64>,
        remaining: &mut usize,
    ) -> Result<Option<Observation<'a>>, Error> {
        let facts = &self.snapshot.facts;
        let end = facts.partition_point(|f| (f.key.entity, f.key.event) <= (entity, event));

        let mut found = None;

        for i in (0..end)
            .rev()
            .take_while(|&i| facts[i].key.entity == entity && facts[i].key.event >= start)
        {
            *remaining = remaining.checked_sub(1).ok_or(Error::Limit)?;

            if let Some(obs) = self.visible(i) {
                found = Some(obs);
                break;
            }
        }

        if let Some(obs) = found
            && max_age.is_some_and(|age| event - obs.fact().key.event > age)
        {
            return Err(Error::Stale(obs.fact().key));
        }

        Ok(found)
    }

    /// Advance in key order without scanning the prefix again. Versions
    /// of an economic event stay together across physical row groups.
    pub fn next_bounded(
        self,
        entity: u64,
        start: u64,
        end: u64,
        after: Option<(u64, u64)>,
        hint: &mut ScanHint,
        work: &mut usize,
    ) -> Result<Option<Observation<'a>>, Error> {
        let facts = &self.snapshot.facts;

        let mut i = if let Some((event, sequence)) = after.filter(|&(e, _)| e >= start) {
            let key = Key { entity, event, sequence };
            let offset = hint.0;

            if offset > 0
                && facts.get(offset - 1).is_some_and(|f| f.key == key)
                && facts.get(offset).is_none_or(|f| f.key > key)
            {
                offset
            } else {
                facts.partition_point(|f| f.key <= key)
            }
        } else {
            self.lower(entity, start)
        };

        while let Some(first) = facts.get(i) {
            if first.key.entity != entity || first.key.event > end {
                break;
            }

            let from = i;

            while facts.get(i).is_some_and(|f| f.key == first.key) {
                *work = work.checked_sub(1).ok_or(Error::Limit)?;
                i += 1;
            }

            if let Some(row) = (from..i).rev().find_map(|j| self.visible(j)) {
                hint.0 = i;

                return Ok(Some(row));
            }
        }

        Ok(None)
    }

    /// Replay each permitted publication, including intermediate revisions,
    /// in key order. The scheduler subsequently orders them by delivery.
    /// Bound work even for a long sequence of withheld versions.
    pub fn publications<E: From<Error>>(
        self,
        entity: u64,
        events: std::ops::Range<u64>,
        work: &mut usize,
        stop: &dyn millrace_base::Cancellation,
        mut emit: impl FnMut(Observation<'a>) -> Result<(), E>,
    ) -> Result<(), E> {
        if events.start > events.end {
            return Err(Error::InvalidWindow.into());
        }

        let first = self.lower(entity, events.start);
        let last = self.lower(entity, events.end);

        *work = work.checked_sub(last - first).ok_or(Error::Limit)?;

        for i in first..last {
            if (i - first).is_multiple_of(4096) && stop.cancelled() {
                return Err(Error::Cancelled.into());
            }

            if let Some(obs) = self.visible(i) {
                emit(obs)?;
            }
        }

        Ok(())
    }

    /// Half-open economic interval. Resolve revisions *before* any user
    /// filter. The caller cannot inspect physical offsets or hidden counts.
    pub fn window(self, entity: u64, start: u64, end: u64) -> Result<impl Iterator<Item = Observation<'a>>, Error> {
        if start > end {
            return Err(Error::InvalidWindow);
        }

        let from = self.lower(entity, start);
        let facts = &self.snapshot.facts[from..self.lower(entity, end)];
        let mut offset = from;

        let mut visible = facts.chunk_by(|a, b| a.key == b.key).filter_map(move |versions| {
            let first = offset;

            offset += versions.len();

            (first..offset).rev().find_map(|i| self.visible(i))
        });

        // Iterator size hints must not reveal withheld observations.
        Ok(std::iter::from_fn(move || visible.next()))
    }
}

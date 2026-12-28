//! A view carries a handle into the preparation context. No paths, reader
//! objects, physical buffers or mutable cursors cross the procedure boundary.
use millrace_numerics::Rational;
use millrace_symbols::Schema;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub struct Cursor {
    pub key: (u64, u64),
    pub event: Rational,
    pub available: Rational,
    pub revision: u32,
    pub payload: super::Data,
}

#[derive(Clone, Debug, PartialEq)]
pub struct View {
    cursor: Option<Arc<Cursor>>,
    schema: Arc<Schema>,
    original: Arc<Schema>,
    projections: Arc<[usize]>,
    source: usize,
    decision: Rational,
    start: Option<Rational>,
    end: Option<Rational>,
}

impl View {
    pub fn new(schema: Arc<Schema>, source: usize, decision: Rational) -> Self {
        Self {
            cursor: None,
            original: schema.clone(),
            schema,
            source,
            decision,
            start: None,
            end: None,
            projections: Arc::default(),
        }
    }

    /// Deferred maps run after selecting the eligible vintage. Keep the
    /// original schema for decoding and the new one for subsequent calls.
    pub fn project(&self, schema: Arc<Schema>, callback: usize) -> Self {
        let mut steps = Vec::with_capacity(self.projections.len() + 1);

        steps.extend_from_slice(&self.projections);
        steps.push(callback);

        Self { schema, projections: steps.into(), ..self.clone() }
    }

    pub fn original(&self) -> &Schema {
        &self.original
    }

    pub fn projections(&self) -> &[usize] {
        &self.projections
    }

    pub fn cursor(&self) -> Option<&Cursor> {
        self.cursor.as_deref()
    }

    pub fn positioned(&self, cursor: Cursor) -> Self {
        Self { cursor: Some(cursor.into()), ..self.clone() }
    }

    pub fn schema(&self) -> &Schema {
        &self.schema
    }

    pub fn source(&self) -> usize {
        self.source
    }

    pub fn decision(&self) -> Rational {
        self.decision
    }

    pub fn bounds(&self) -> (Option<Rational>, Option<Rational>) {
        (self.start, self.end)
    }

    pub fn known_at(&self, cutoff: Rational) -> Self {
        Self {
            cursor: None,
            decision: cutoff.min(self.decision),
            ..self.clone()
        }
    }

    pub fn since(&self, start: Rational) -> Self {
        let lower = self.start.map_or(start, |s| s.max(start));

        Self {
            cursor: None,
            start: Some(lower),
            end: self.end.map(|end| end.max(lower)),
            ..self.clone()
        }
    }

    pub fn window(&self, start: Rational, end: Rational) -> Option<Self> {
        if start > end {
            return None;
        }

        let lo = self.start.map_or(start, |s| s.max(start));
        let hi = self.end.map_or(end, |s| s.min(end));

        Some(Self {
            cursor: None,
            start: Some(lo),
            end: Some(hi.max(lo)),
            ..self.clone()
        })
    }
}

//! A view carries a handle into the preparation context. No paths, reader
//! objects, physical buffers or mutable cursors cross the procedure boundary.
use millrace_numerics::Rational;
use millrace_symbols::Schema;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct View {
    schema: Arc<Schema>,
    source: usize,
    decision: Rational,
    start: Option<Rational>,
    end: Option<Rational>,
}

impl View {
    pub fn new(schema: Arc<Schema>, source: usize, decision: Rational) -> Self {
        Self { schema, source, decision, start: None, end: None }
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
            decision: cutoff.min(self.decision),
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
            start: Some(lo),
            end: Some(hi.max(lo)),
            ..self.clone()
        })
    }
}

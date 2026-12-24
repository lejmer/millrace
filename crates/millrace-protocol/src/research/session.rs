use super::{Audience, ResearchRecord, ResearchScope};
use std::cell::Cell;
use std::io::{self, Write};

/// The trusted host opens one session per captured operation. Client
/// requests never supply scope, assignments or identity to the writer.
pub struct ResearchSession {
    scope: ResearchScope,
    state: Cell<State>,
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    Fresh,
    Started,
    Captured,
    Revoked,
}

/// Opaque. The borrow pins both the issuer's identity and the result.
pub struct ResearchEnvelope<'s, 'a, 'q, 'm> {
    issuer: &'s ResearchSession,
    record: ResearchRecord<'a, 'q, 'm>,
}

fn denied() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "research session mismatch or access denied",
    )
}

impl ResearchSession {
    /// Host authority boundary. The host must authenticate the audience
    /// and allocate the model and experiment identities before capture.
    pub fn new(scope: ResearchScope) -> Self {
        Self {
            scope,
            state: Cell::new(State::Fresh),
        }
    }

    pub fn revoke(&self) {
        self.state.set(State::Revoked);
    }

    /// Reserve this identity even if the operation fails before producing
    /// exportable evidence. A retry is a distinct attempt.
    pub fn begin(&self) -> io::Result<ResearchCapture<'_>> {
        if self.scope.audience != Audience::PrivilegedResearch || self.state.get() != State::Fresh {
            return Err(denied());
        }
        self.state.set(State::Started);
        Ok(ResearchCapture(self))
    }

    /// Check the exact issuing session again before touching the sink.
    /// Discard a partial record on I/O failure.
    pub fn write_json(
        &self,
        evidence: &ResearchEnvelope<'_, '_, '_, '_>,
        out: impl Write,
    ) -> io::Result<()> {
        if !std::ptr::eq(self, evidence.issuer) || self.state.get() != State::Captured {
            return Err(denied());
        }
        evidence.record.write_json(self.scope, out)
    }
}

pub struct ResearchCapture<'s>(&'s ResearchSession);

impl<'s> ResearchCapture<'s> {
    pub fn capture<'a, 'q, 'm>(
        self,
        record: ResearchRecord<'a, 'q, 'm>,
    ) -> io::Result<ResearchEnvelope<'s, 'a, 'q, 'm>> {
        if self.0.state.get() != State::Started {
            return Err(denied());
        }
        self.0.state.set(State::Captured);
        Ok(ResearchEnvelope {
            issuer: self.0,
            record,
        })
    }
}

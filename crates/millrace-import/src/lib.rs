//! Shared physical reader contract. Pin the bytes actually decoded, not a path.
mod identity;
mod input;
mod projection;
pub mod provider;

pub use bytes::Bytes;
pub use identity::Crosswalk;
pub use input::{Cursor, Input, load_indexed};
use millrace_base::{Cancellation, Cancelled};
use millrace_data::{Snapshot, Source};
pub use projection::{Batch, Field, Mapping, Role};
use sha2::{Digest, Sha256};
use std::io::Read;

#[derive(Debug)]
pub enum Error {
    Cancelled,
    Capability,
    Changed,
    Disconnected,
    Io(std::io::Error),
    Budget,
    Schema,
    Location,
    Field(usize),
    Value {
        field: usize,
        row: usize,
    },
    /// Zero-based physical record (including header) and column.
    Malformed {
        record: usize,
        column: usize,
    },
    Format,
    Data(millrace_data::Error),
}

impl From<Cancelled> for Error {
    fn from(_: Cancelled) -> Self {
        Self::Cancelled
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

#[derive(Clone, Copy)]
pub struct Limits {
    pub bytes: usize,
    pub rows: usize,
    pub cells: usize,
    pub batch: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            bytes: usize::MAX,
            rows: usize::MAX,
            cells: usize::MAX,
            batch: 4096,
        }
    }
}

/// A snapshot provider can supply a pinned buffer from a file, an immutable
/// object store or memory. A live stream must be captured before replay.
pub trait Reader {
    fn identity(&self) -> Vec<u8>;

    fn decode(&self, input: Input, projection: &mut Batch<'_>, stop: &dyn Cancellation) -> Result<(), Error>;
}

pub fn load(
    mut stream: impl Read,
    reader: &dyn Reader,
    mapping: &Mapping,
    limits: Limits,
    stop: &dyn Cancellation,
) -> Result<Snapshot, Error> {
    stop.check()?;

    let mut batch = Batch::new(mapping, limits)?;
    let mut h = projection_hash(mapping, b'F', &reader.identity());

    let mut bytes = Vec::new();
    let mut scratch = vec![0u8; 65536];

    loop {
        stop.check()?;

        let n = match stream.read(&mut scratch) {
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            result => result?,
        };

        if n == 0 {
            break;
        }

        if n > limits.bytes - bytes.len() {
            return Err(Error::Budget);
        }

        h.update(&scratch[..n]);
        bytes.extend_from_slice(&scratch[..n]);
    }

    reader.decode(Bytes::from(bytes).into(), &mut batch, stop)?;

    batch.finish(h.finalize().into(), stop)
}

fn projection_hash(mapping: &Mapping, kind: u8, encoding: &[u8]) -> Sha256 {
    let mut h = Sha256::new();

    h.update(b"millrace physical projection");
    h.update([kind]);

    h.update((encoding.len() as u64).to_le_bytes());
    h.update(encoding);
    h.update(mapping.context);

    for f in &mapping.fields {
        h.update((f.name.len() as u64).to_le_bytes());
        h.update(f.name.as_bytes());
        h.update(f.role.signature());

        if let Role::Identity(crosswalk) = &f.role {
            h.update([3]);
            h.update(crosswalk.registry.fingerprint());
        }

        if let Some(encoding) = f.role.encoding() {
            use millrace_symbols::Encoding;

            match encoding {
                Encoding::Text(map) => {
                    h.update([1]);
                    h.update((map.len() as u64).to_le_bytes());

                    for (word, code) in map {
                        h.update((word.len() as u64).to_le_bytes());
                        h.update(word.as_bytes());
                        h.update((*code as u64).to_le_bytes());
                    }
                }
                Encoding::Integer(map) => {
                    h.update([2]);
                    h.update((map.len() as u64).to_le_bytes());

                    for (number, code) in map {
                        h.update(number.to_le_bytes());
                        h.update((*code as u64).to_le_bytes());
                    }
                }
            }
        }
    }

    h
}

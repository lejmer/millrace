//! Source consistency before observation. Transactional cursors supply
//! typed projections. A forward-only transport supplies a finite, pinned
//! recording that the ordinary file readers can reopen without a provider.
use crate::{Batch, Bytes, Cancellation, Error, Limits, Mapping, Reader, Snapshot, projection_hash};
use sha2::{Digest, Sha256};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Consistency {
    Snapshot,
    Recorded,
}

#[derive(Clone, Copy, Debug)]
pub struct Capabilities {
    pub consistency: Consistency,
    pub ordered: bool,
    pub projection: bool,
    pub seek: bool,
    pub replay: bool,
    pub cancellation: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Requirements {
    pub projection: bool,
    pub seek: bool,
    pub replay: bool,
}

impl Requirements {
    fn check(self, cap: Capabilities, mode: Consistency) -> Result<(), Error> {
        if cap.consistency != mode
            || !cap.ordered
            || !cap.cancellation
            || self.projection && !cap.projection
            || self.seek && !cap.seek
            || self.replay && !cap.replay
        {
            return Err(Error::Capability);
        }

        Ok(())
    }
}

/// A revision pins the provider, transaction and query including filters.
/// A successful read must append exactly the reported number of complete
/// rows in logical key/revision order. Zero commits the end of the stream.
pub trait Transaction {
    fn capabilities(&self) -> Capabilities;

    fn revision(&self) -> [u8; 32];

    fn read(&mut self, projection: &mut Batch<'_>, stop: &dyn Cancellation) -> Result<usize, Error>;
}

pub fn project(
    cursor: &mut dyn Transaction,
    requirements: Requirements,
    mapping: &Mapping,
    limits: Limits,
    stop: &dyn Cancellation,
) -> Result<Snapshot, Error> {
    stop.check()?;
    requirements.check(cursor.capabilities(), Consistency::Snapshot)?;

    let mut batch = Batch::new(mapping, limits)?;
    let revision = cursor.revision();
    let mut hash = projection_hash(mapping, b'T', b"transaction");

    hash.update(revision);

    loop {
        stop.check()?;

        let start = batch.begin_batch()?;
        let n = cursor.read(&mut batch, stop)?;

        if cursor.revision() != revision {
            return Err(Error::Changed);
        }

        if n > limits.batch || batch.rows()?.checked_sub(start) != Some(n) {
            return Err(Error::Format);
        }

        if n == 0 {
            break;
        }
    }

    batch.finish(hash.finalize().into(), stop)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub revision: [u8; 32],
    pub length: u64,
    pub sha256: [u8; 32],
}

pub struct Packet {
    pub offset: u64,
    pub bytes: Bytes,
}

/// Offsets refer to the unmodified byte stream. A reconnect may repeat
/// a prefix of bytes already delivered. It may never change that prefix.
pub trait Feed {
    fn capabilities(&self) -> Capabilities;

    fn manifest(&self) -> Manifest;

    fn next(&mut self, max_bytes: usize, stop: &dyn Cancellation) -> Result<Option<Packet>, Error>;

    fn reconnect(&mut self, received: u64, stop: &dyn Cancellation) -> Result<(), Error>;
}

pub struct Capture {
    manifest: Manifest,
    bytes: Bytes,
}

impl Capture {
    pub fn record(
        feed: &mut dyn Feed,
        requirements: Requirements,
        limits: Limits,
        mut retries: usize,
        stop: &dyn Cancellation,
    ) -> Result<Self, Error> {
        stop.check()?;
        requirements.check(feed.capabilities(), Consistency::Recorded)?;

        let manifest = feed.manifest();
        let size = usize::try_from(manifest.length).map_err(|_| Error::Budget)?;

        if size > limits.bytes {
            return Err(Error::Budget);
        }

        let mut bytes = Vec::new();

        bytes.try_reserve_exact(size).map_err(|_| Error::Budget)?;

        let packet_limit = limits.bytes.clamp(1, 65536);
        let mut digest = Sha256::new();

        loop {
            stop.check()?;

            if feed.manifest() != manifest {
                return Err(Error::Changed);
            }

            let packet = match feed.next(packet_limit, stop) {
                Ok(Some(packet)) => packet,
                Ok(None) if bytes.len() == size => break,
                Ok(None) | Err(Error::Disconnected) if retries > 0 => {
                    retries -= 1;
                    feed.reconnect(bytes.len() as u64, stop)?;
                    continue;
                }
                Ok(None) => return Err(Error::Disconnected),
                Err(e) => return Err(e),
            };

            let start = usize::try_from(packet.offset).map_err(|_| Error::Format)?;

            if start > bytes.len() || packet.bytes.is_empty() || packet.bytes.len() > packet_limit {
                return Err(Error::Format);
            }

            let overlap = (bytes.len() - start).min(packet.bytes.len());

            if bytes[start..start + overlap] != packet.bytes[..overlap] {
                return Err(Error::Changed);
            }

            let new = &packet.bytes[overlap..];

            if new.is_empty() {
                retries = retries.checked_sub(1).ok_or(Error::Budget)?;
                continue;
            }

            if new.len() > size - bytes.len() {
                return Err(Error::Changed);
            }

            digest.update(new);
            bytes.extend_from_slice(new);
        }

        if feed.manifest() != manifest || <[u8; 32]>::from(digest.finalize()) != manifest.sha256 {
            return Err(Error::Changed);
        }

        stop.check()?;

        Ok(Self { manifest, bytes: bytes.into() })
    }

    pub fn restore(manifest: Manifest, bytes: Bytes, limits: Limits, stop: &dyn Cancellation) -> Result<Self, Error> {
        stop.check()?;

        if bytes.len() > limits.bytes {
            return Err(Error::Budget);
        }

        if bytes.len() as u64 != manifest.length {
            return Err(Error::Changed);
        }

        let mut digest = Sha256::new();

        for chunk in bytes.chunks(65536) {
            stop.check()?;
            digest.update(chunk);
        }

        if <[u8; 32]>::from(digest.finalize()) != manifest.sha256 {
            return Err(Error::Changed);
        }

        Ok(Self { manifest, bytes })
    }

    pub fn manifest(&self) -> Manifest {
        self.manifest
    }

    pub fn bytes(&self) -> Bytes {
        self.bytes.clone()
    }

    pub fn replay(
        &self,
        reader: &dyn Reader,
        mapping: &Mapping,
        limits: Limits,
        stop: &dyn Cancellation,
    ) -> Result<Snapshot, Error> {
        stop.check()?;

        if self.bytes.len() > limits.bytes {
            return Err(Error::Budget);
        }

        let mut projection = Batch::new(mapping, limits)?;
        let mut hash = projection_hash(mapping, b'R', &reader.identity());

        hash.update(b"recorded");
        hash.update(self.manifest.revision);
        hash.update(self.manifest.length.to_le_bytes());
        hash.update(self.manifest.sha256);
        reader.decode(self.bytes().into(), &mut projection, stop)?;

        projection.finish(hash.finalize().into(), stop)
    }
}

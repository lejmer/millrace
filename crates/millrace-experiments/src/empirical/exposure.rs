//! Serialise disclosure decisions independently of run and checkpoint state.
//! Each namespace is one externally identified outcome series. A revision
//! of the same event cannot restore eligibility.
use super::Dataset;
use millrace_base::Cancellation;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{File, OpenOptions, TryLockError};
use std::io::{self, Read, Write};
use std::path::Path;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Registration {
    pub series: String,
    pub protocol: String,
    pub authority: String,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(into = "&'static str")]
pub enum Disclosure {
    Untracked,
    Registered,
    Reused,
}

impl From<Disclosure> for &'static str {
    fn from(value: Disclosure) -> Self {
        match value {
            Disclosure::Registered => "registered",
            Disclosure::Untracked => "untracked",
            Disclosure::Reused => "reused",
        }
    }
}

/// Stable subject, shock or other dependence identities. Several keys
/// may apply to one decision. Each must fit in one independent unit.
pub type Memberships = BTreeMap<String, Vec<u64>>;

pub fn validate_groups(data: &Dataset, blocks: Option<&[u64]>, groups: &Memberships) -> Result<(), super::Failure> {
    for (name, members) in groups {
        if name.trim().is_empty() || members.is_empty() || members.windows(2).any(|p| p[0] >= p[1]) {
            return Err(super::Failure::Schema);
        }

        let unit = |t| {
            if t < data.split {
                None
            } else if let Some(starts) = blocks {
                Some(starts.partition_point(|&start| start <= t) as u64)
            } else if data.independent_holdout {
                Some(t)
            } else {
                Some(0)
            }
        };

        let first = unit(members[0]);

        for &t in members {
            if data.decisions.binary_search(&t).is_err() || unit(t) != first {
                return Err(super::Failure::Dependence);
            }
        }
    }

    Ok(())
}

fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

/// Reserve the entire family before evaluating any protected label.
/// Training labels count as prior exposure for a subsequent holdout.
/// A byte-identical replay returns the original classification.
pub fn reserve(
    root: &Path,
    registration: &Registration,
    dataset: &Dataset,
    observer: u64,
    request: [u8; 32],
) -> io::Result<Disclosure> {
    reserve_grouped(root, registration, dataset, observer, request, &BTreeMap::new())
}

pub fn reserve_grouped(
    root: &Path,
    registration: &Registration,
    dataset: &Dataset,
    observer: u64,
    request: [u8; 32],
    groups: &Memberships,
) -> io::Result<Disclosure> {
    Reservation { request, observer, reused: false, stop: &|| false }.commit(root, registration, dataset, groups)
}

/// A replay can import an earlier loss of eligibility. It cannot grant
/// registered status against an existing conflicting local reservation.
pub struct Reservation<'a> {
    pub request: [u8; 32],
    pub observer: u64,
    pub reused: bool,
    pub stop: &'a dyn Cancellation,
}

impl Reservation<'_> {
    fn check(&self) -> io::Result<()> {
        self.stop.check().map_err(|_| io::ErrorKind::Interrupted.into())
    }

    fn lock(&self, file: &File) -> io::Result<()> {
        loop {
            self.check()?;

            match file.try_lock() {
                Ok(()) => return Ok(()),
                Err(TryLockError::Error(e)) => return Err(e),
                Err(TryLockError::WouldBlock) => std::thread::sleep(std::time::Duration::from_millis(1)),
            }
        }
    }

    pub fn commit(
        &self,
        root: &Path,
        registration: &Registration,
        dataset: &Dataset,
        groups: &Memberships,
    ) -> io::Result<Disclosure> {
        self.check()?;

        if [
            &registration.series,
            &registration.protocol,
            &registration.authority,
        ]
        .iter()
        .any(|name| name.trim().is_empty())
            || dataset.decisions.last().and_then(|t| t.checked_add(dataset.horizon)).is_none()
            || dataset.horizon == 0
            || dataset.decisions.windows(2).any(|p| p[0] >= p[1])
        {
            return Err(invalid());
        }

        let series = Sha256::digest(registration.series.as_bytes());

        let events = dataset.decisions.iter().map(|t| (t + dataset.horizon).to_le_bytes());
        let mut next = dataset.decisions.partition_point(|&t| t < dataset.split);

        let mut status = self.reserve_frame(&root.join(format!("{series:x}.history")), events, move |bytes| {
            let event = u64::from_le_bytes(bytes);

            while let Some(&decision) = dataset.decisions.get(next) {
                let end = decision + dataset.horizon;

                if end >= event {
                    return end == event;
                }

                next += 1;
            }

            false
        })?;

        // One additional journal for all subjects and shocks, independent
        // of series names. No output precedes both durable reservations.
        if !groups.is_empty() {
            let mut uses = BTreeMap::new();

            for (key, members) in groups {
                self.check()?;

                let last = *members.last().ok_or_else(invalid)?;

                uses.insert(<[u8; 32]>::from(Sha256::digest(key.as_bytes())), last >= dataset.split);
            }

            let exposed = self.reserve_frame(&root.join("memberships.history"), uses.keys().copied(), |key| {
                uses.get(&key) == Some(&true)
            })?;

            if exposed == Disclosure::Reused {
                status = exposed;
            }
        }

        Ok(status)
    }

    fn reserve_frame<const N: usize>(
        &self,
        path: &Path,
        events: impl ExactSizeIterator<Item = [u8; N]> + Clone,
        protected: impl FnMut([u8; N]) -> bool + Clone,
    ) -> io::Result<Disclosure> {
        let mut file = OpenOptions::new().create(true).read(true).append(true).open(path)?;

        self.lock(&file)?;

        let Self { request, observer, reused, .. } = *self;

        let mut status = Disclosure::Registered;
        let mut remaining = file.metadata()?.len();

        let mut reader = io::BufReader::new(&file);
        let mut replay = None;

        while remaining > 0 {
            self.check()?;

            let header = read::<49>(&mut reader)?;
            let count = u64::from_le_bytes(header[40..48].try_into().unwrap());

            let bytes = count
                .checked_mul(N as u64)
                .and_then(|n| n.checked_add(81))
                .ok_or_else(invalid)?;

            remaining = remaining.checked_sub(bytes).ok_or_else(invalid)?;

            let mut digest = Sha256::new().chain_update(header);

            // Reset the sorted merge cursor for each prior attempt.
            let mut protected = protected.clone();

            let identical = header[..32] == request && header[32..40] == observer.to_le_bytes();
            let mut expected = events.clone();

            if header[48] > 1 || (identical && count != expected.len() as u64) {
                return Err(invalid());
            }

            for index in 0..count {
                if index % 256 == 0 {
                    self.check()?;
                }

                let bytes = read::<N>(&mut reader)?;

                if identical && expected.next() != Some(bytes) {
                    return Err(invalid());
                }

                digest.update(bytes);

                if status != Disclosure::Reused && protected(bytes) {
                    status = Disclosure::Reused;
                }
            }

            if read::<32>(&mut reader)? != <[u8; 32]>::from(digest.finalize()) {
                return Err(invalid());
            }

            if identical {
                replay = Some(match header[48] {
                    0 => Disclosure::Registered,
                    1 => Disclosure::Reused,
                    _ => return Err(invalid()),
                });
            }
        }

        // From here, finish the frame even if the caller cancels. A partial
        // write must never be treated as a completed reservation.
        self.check()?;

        if let Some(prior) = replay
            && (!reused || prior == Disclosure::Reused)
        {
            return Ok(prior);
        }

        if reused {
            status = Disclosure::Reused;
        }

        let mut digest = Sha256::new();
        let mut out = io::BufWriter::new(&mut file);

        let mut append = |bytes: &[u8]| {
            digest.update(bytes);

            out.write_all(bytes)
        };

        append(&request)?;
        append(&observer.to_le_bytes())?;
        append(&(events.len() as u64).to_le_bytes())?;
        append(&[u8::from(status == Disclosure::Reused)])?;

        for event in events {
            append(&event)?;
        }

        out.write_all(&digest.finalize())?;
        out.flush()?;
        out.get_ref().sync_all()?;

        Ok(status)
    }
}

fn read<const N: usize>(file: &mut impl Read) -> io::Result<[u8; N]> {
    let mut bytes = [0; N];

    file.read_exact(&mut bytes)?;

    Ok(bytes)
}

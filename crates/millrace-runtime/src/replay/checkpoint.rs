use super::journal::{Commands, Journal, put, take_word};
use super::manifest::{Stamp, receipt};
use super::{CheckpointError, ReplayContext, ReplayRevision, ReplayRun, TraceCursor};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::Arc;

type Result<T> = std::result::Result<T, CheckpointError>;
const MAGIC: &[u8; 8] = b"MRCP0001";
const EXACT_ENGINE: u64 = 1;
const HEADER: usize = 8 + 16 * 8;
const TRAILER: usize = 8;

/// The parent tuple carries its run ID, settlement sequence and checkpoint
/// checksum. The last field distinguishes independent edits at the same time.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CheckpointManifest {
    pub revision: ReplayRevision,
    pub run_id: u64,
    pub parent: Option<(u64, u64, u64)>,
    pub settlements: u64,
    pub activations: u64,
    pub external_batches: u64,
    pub journal_bytes: usize,
}

/// An immutable sealed prefix. Cloning shares the validated envelope.
#[derive(Clone)]
pub struct Checkpoint {
    bytes: Arc<Vec<u8>>,
    manifest: CheckpointManifest,
    stamps: [u64; 3],
    state: u64,
    checksum: u64,
}

fn checksum(bytes: &[u8]) -> u64 {
    let mut stamp = Stamp::new();
    stamp.word(bytes.len() as u64);
    let (words, rest) = bytes.as_chunks::<8>();
    for w in words {
        stamp.word(u64::from_le_bytes(*w));
    }
    for &b in rest {
        stamp.word(b.into());
    }
    stamp.finish()
}

impl ReplayRun<'_> {
    pub fn checkpoint(&self) -> Checkpoint {
        let [prefix, suffix] = self.journal.parts();
        let size = prefix.len() + suffix.len();
        let state = receipt(&self.state);
        let manifest = CheckpointManifest {
            revision: self.context.revision,
            run_id: self.run_id,
            parent: self.parent,
            settlements: self.settlement().sequence(),
            activations: self
                .simulation()
                .and_then(|s| s.latest())
                .map_or(0, |b| b.sequence()),
            external_batches: self.settlement().external.sequence(),
            journal_bytes: size,
        };
        let mut bytes = Vec::with_capacity(HEADER + size + TRAILER);
        bytes.extend_from_slice(MAGIC);
        let rev = manifest.revision;
        let (id, seq, digest) = self.parent.unwrap_or_default();
        let stamps = self.context.stamps;
        for value in [
            EXACT_ENGINE,
            rev.model,
            rev.calendar,
            rev.data,
            stamps[0],
            stamps[1],
            stamps[2],
            self.run_id,
            self.parent.is_some().into(),
            id,
            seq,
            digest,
            manifest.settlements,
            manifest.activations,
            manifest.external_batches,
            state,
        ] {
            put(&mut bytes, value);
        }
        debug_assert_eq!(bytes.len(), HEADER);
        bytes.extend_from_slice(prefix);
        bytes.extend_from_slice(suffix);
        let checksum = checksum(&bytes);
        put(&mut bytes, checksum);
        Checkpoint {
            bytes: Arc::new(bytes),
            manifest,
            stamps,
            state,
            checksum,
        }
    }
}

impl Checkpoint {
    pub(super) fn child_lineage(&self, id: u64) -> Result<(u64, u64, u64)> {
        let m = self.manifest;
        if id == m.run_id {
            return Err(CheckpointError::Incompatible("child identity"));
        }
        Ok((m.run_id, m.settlements, self.checksum))
    }

    pub fn manifest(&self) -> CheckpointManifest {
        self.manifest
    }
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }
    pub(super) fn commands(&self) -> &[u8] {
        &self.bytes[HEADER..self.bytes.len() - TRAILER]
    }

    /// Parse the envelope only. Context compatibility and evidence are
    /// verified by restore before a candidate becomes visible.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        Self::parse(std::borrow::Cow::Borrowed(bytes))
    }

    fn parse(bytes: std::borrow::Cow<'_, [u8]>) -> Result<Self> {
        if bytes.len() < HEADER + TRAILER || !bytes.starts_with(MAGIC) {
            return Err(CheckpointError::Format("version or length"));
        }
        let (body, tail) = bytes.split_at(bytes.len() - TRAILER);
        let digest = checksum(body);
        if tail != digest.to_le_bytes() {
            return Err(CheckpointError::Format("checksum"));
        }
        let mut input = &body[8..];
        let mut word = || take_word(&mut input);
        if word()? != EXACT_ENGINE {
            return Err(CheckpointError::Incompatible("exact engine"));
        }
        let revision = ReplayRevision {
            model: word()?,
            calendar: word()?,
            data: word()?,
        };
        let stamps = [word()?, word()?, word()?];
        let run_id = word()?;
        let flag = word()?;
        let entry = (word()?, word()?, word()?);
        let settlements = word()?;
        let parent = match flag {
            0 if entry == (0, 0, 0) => None,
            1 if entry.0 != run_id && entry.1 <= settlements => Some(entry),
            _ => return Err(CheckpointError::Format("parent")),
        };
        let activations = word()?;
        let external_batches = word()?;
        let state = word()?;
        let journal_bytes = input.len();
        if external_batches > settlements || activations > (journal_bytes / 3) as u64 {
            return Err(CheckpointError::Format("sequence"));
        }
        let manifest = CheckpointManifest {
            revision,
            run_id,
            parent,
            settlements,
            activations,
            external_batches,
            journal_bytes,
        };
        Ok(Self {
            bytes: Arc::new(bytes.into_owned()),
            manifest,
            stamps,
            state,
            checksum: digest,
        })
    }

    pub fn load(path: impl AsRef<Path>, max_bytes: usize) -> Result<Self> {
        let file = File::open(path)?;
        let len = file.metadata()?.len();
        if len > max_bytes as u64 {
            return Err(CheckpointError::Capacity);
        }
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(len as usize)
            .map_err(|_| CheckpointError::Capacity)?;
        bytes.resize(len as usize, 0);
        let mut reader = file;
        reader.read_exact(&mut bytes)?;
        if reader.read(&mut [0])? != 0 {
            return Err(CheckpointError::Format("file changed while reading"));
        }
        Self::parse(std::borrow::Cow::Owned(bytes))
    }

    /// Sync a newly created sibling before replacing the destination.
    /// A concurrent writer or stale temporary file fails without truncation.
    pub fn save(&self, path: impl AsRef<Path>) -> Result<()> {
        let path = path.as_ref();
        let mut name = path.as_os_str().to_owned();
        name.push(".partial");
        let temp = Path::new(&name);
        let mut file = OpenOptions::new().write(true).create_new(true).open(temp)?;
        let result = (|| -> std::io::Result<()> {
            file.write_all(&self.bytes)?;
            file.sync_all()?;
            drop(file);
            fs::rename(temp, path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(temp);
        }
        result?;
        Ok(())
    }
}

impl<'a> ReplayContext<'a> {
    /// Reconstruct privately from the pinned input prefix. This emits no
    /// observer callbacks. Only the remaining suffix can be stepped live.
    pub fn restore(
        &self,
        checkpoint: &Checkpoint,
        additional_bytes: usize,
    ) -> Result<ReplayRun<'a>> {
        let m = checkpoint.manifest;
        if m.revision != self.revision {
            return Err(CheckpointError::Incompatible("authored revisions"));
        }
        for (i, name) in [
            "settlement plan",
            "numerical plan",
            "initial data or capacity",
        ]
        .into_iter()
        .enumerate()
        {
            if self.stamps[i] != checkpoint.stamps[i] {
                return Err(CheckpointError::Incompatible(name));
            }
        }
        let plan = self.opening.plan();
        let max = plan.schedule().deliveries().len() as u64
            + plan.notice_capacity() as u64
            + plan.advances().len() as u64;
        if m.settlements > max {
            return Err(CheckpointError::Format("settlement count"));
        }
        let commands = Commands::new([checkpoint.commands(), &[]]);
        let mut replay = TraceCursor::new(*self, commands, m.settlements)?;
        while replay.next_commit()?.is_some() {}
        let mut state = replay.into_state();
        if state.settlement.external.sequence() != m.external_batches
            || state
                .simulation
                .as_ref()
                .and_then(|s| s.latest())
                .map_or(0, |b| b.sequence())
                != m.activations
            || receipt(&state) != checkpoint.state
        {
            return Err(CheckpointError::Evidence {
                sequence: m.settlements,
            });
        }
        state.settlement.ledger.reset_staging();
        if let Some(sim) = &mut state.simulation {
            sim.reset_worker();
        }
        Ok(ReplayRun {
            context: *self,
            state,
            run_id: m.run_id,
            parent: m.parent,
            journal: Journal::new(Some(checkpoint.clone()), additional_bytes, self.kernel)?,
        })
    }

    /// The caller assigns a distinct ID in its experiment namespace.
    pub fn branch(
        &self,
        checkpoint: &Checkpoint,
        child_id: u64,
        additional_bytes: usize,
    ) -> Result<ReplayRun<'a>> {
        let parent = checkpoint.child_lineage(child_id)?;
        let mut child = self.restore(checkpoint, additional_bytes)?;
        child.run_id = child_id;
        child.parent = Some(parent);
        Ok(child)
    }
}

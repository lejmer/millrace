//! Settled evidence is external to the restart image. Only the runtime
//! advances a cut, after admission and before the infallible batch commit.
mod reader;
mod segment;

pub use reader::{SettledTrades, Trades};

use super::Run;
use millrace_diagnostics::dynamics::Fault;
use millrace_markets::{State, Trade};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub(super) struct Seal {
    count: u64,
    last: Option<usize>,
    digest: segment::Hash,
}

fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

fn path(root: &Path, venue: usize) -> PathBuf {
    root.join(format!("venue-{venue}.mrt"))
}

struct Lane {
    file: File,
    identity: segment::Hash,
    staged: Option<Seal>,
    at_end: bool,
}

pub(super) struct Archive {
    root: PathBuf,
    _writer: File,
    lanes: Vec<Lane>,
    pub(super) cuts: Vec<Seal>,
    touched: Vec<usize>,
}

impl Archive {
    pub(super) fn open(
        root: &Path,
        plan: &super::DynamicPlan,
        realisation: millrace_symbols::dynamics::Realisation,
        state: &State,
        saved: Option<Vec<Seal>>,
    ) -> io::Result<Box<Self>> {
        let n = plan.market.venues.len();

        if plan.trace || saved.as_ref().is_some_and(|cuts| cuts.len() != n) {
            return Err(invalid());
        }

        let create = saved.is_none();

        if create {
            std::fs::create_dir(root)?;
        }

        let root = root.canonicalize()?;

        let writer = OpenOptions::new()
            .write(true)
            .create_new(create)
            .open(root.join("writer.lock"))?;

        writer.try_lock().map_err(io::Error::from)?;

        let mut lanes = Vec::with_capacity(n);
        let mut cuts = Vec::with_capacity(n);
        let mut total = state.resident_count() as u64;

        for venue in 0..n {
            let mut file = OpenOptions::new()
                .read(true)
                .write(true)
                .create_new(create)
                .open(path(&root, venue))?;

            let identity: segment::Hash = Sha256::new()
                .chain_update(b"millrace.trade-archive")
                .chain_update(plan.digest)
                .chain_update(realisation.seed.to_le_bytes())
                .chain_update(realisation.replicate.to_le_bytes())
                .chain_update(realisation.group.to_le_bytes())
                .chain_update((venue as u64).to_le_bytes())
                .finalize()
                .into();

            let origin = Seal { count: 0, last: None, digest: identity };

            let cut = if let Some(saved) = &saved {
                let cut = saved[venue];

                segment::verify(&mut file, venue as u32, identity, cut)?;

                if let Some(last) = cut.last
                    && (last >= state.trade_count()
                        || state.unsettled(venue as u32).next().is_some_and(|(first, _)| first <= last))
                {
                    return Err(invalid());
                }

                cut
            } else {
                file.write_all(&identity)?;
                file.sync_all()?;

                origin
            };

            total = total.checked_add(cut.count).ok_or_else(invalid)?;
            lanes.push(Lane { file, identity, staged: None, at_end: create });
            cuts.push(cut);
        }

        if total != state.trade_count() as u64 {
            return Err(invalid());
        }

        #[cfg(unix)]
        if create {
            File::open(&root)?.sync_all()?;
            File::open(root.parent().ok_or_else(invalid)?)?.sync_all()?;
        }

        Ok(Box::new(Self {
            root,
            _writer: writer,
            lanes,
            cuts,
            touched: Vec::new(),
        }))
    }

    pub(super) fn stage(&mut self, rows: impl Iterator<Item = (usize, Trade)>) -> Result<(), Fault> {
        for (id, trade) in rows {
            let venue = trade.venue as usize;
            let lane = &mut self.lanes[venue];

            if lane.staged.is_none() {
                self.touched.push(venue);
            }

            let cut = lane.staged.unwrap_or(self.cuts[venue]);

            match segment::append(&mut lane.file, cut, id, trade, &mut lane.at_end) {
                Ok(next) => lane.staged = Some(next),
                Err(_) => {
                    for i in self.touched.drain(..) {
                        self.lanes[i].staged = None;
                        self.lanes[i].at_end = false;
                    }

                    return Err(Fault::TradeArchive);
                }
            }
        }

        for i in self.touched.drain(..) {
            self.cuts[i] = self.lanes[i].staged.take().expect("staged venue");
        }

        Ok(())
    }

    pub(super) fn sync(&self) -> io::Result<()> {
        for (i, lane) in self.lanes.iter().enumerate() {
            lane.file.sync_all()?;

            // Verify through the reader path. A still-open descriptor may
            // refer to an unlinked file and cannot establish recoverability.
            let mut reader = File::open(path(&self.root, i))?;

            segment::verify(&mut reader, i as u32, lane.identity, self.cuts[i])?;
        }

        Ok(())
    }
}

impl Run<'_> {
    /// Select bounded trade retention on a fresh, untraced run. The caller
    /// keeps the immutable source inputs and this directory alongside saves.
    pub fn archive_trades(&mut self, root: &Path) -> io::Result<()> {
        if self.sequence() != 0 || self.archive.is_some() || self.plan.trace {
            return Err(io::ErrorKind::InvalidInput.into());
        }

        self.archive = Some(Archive::open(root, self.plan, self.realisation(), self.market(), None)?);
        self.data.market.attach_outstanding(Box::default());

        Ok(())
    }

    /// Checkpointing also performs this barrier. Without a save, call it
    /// before publishing a final report or dataset.
    pub fn sync_trades(&self) -> io::Result<()> {
        if let Some(archive) = &self.archive {
            archive.sync()?;
        }

        Ok(())
    }
}

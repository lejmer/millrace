use super::{Audit, CURRENT, EXTRA, OLD, checksum, fingerprint};
use crate::book::{Book, Recovery};
use millrace_protocol::host::Command;
use std::{
    collections::BTreeMap,
    fs::OpenOptions,
    io::{self, ErrorKind::InvalidData, Read, Write},
    path::Path,
};

struct Record {
    result: [u8; 32],
    image: Vec<u8>,
    growth: usize,
    skip: bool,
}

fn decode(bytes: &[u8]) -> io::Result<(Option<String>, Command)> {
    if bytes.starts_with(b"[") {
        serde_json::from_slice(bytes).map_err(|_| InvalidData.into())
    } else {
        Ok((None, serde_json::from_slice(bytes).map_err(|_| InvalidData)?))
    }
}

impl Audit {
    pub fn open(path: Option<&Path>, capacity: usize, book: &mut Book) -> io::Result<Self> {
        let mut audit = Self {
            file: None,
            extended: false,
            records: vec![],
            remaining: capacity,
            last: [0; 32],
            fenced: false,
            receipts: BTreeMap::new(),
            recovered: 0,
        };

        let Some(path) = path else {
            return Ok(audit);
        };

        let mut file = OpenOptions::new().read(true).append(true).create(true).open(path)?;

        file.try_lock()?;

        let size = file.metadata()?.len();
        let mut header = *CURRENT;

        if size == 0 {
            file.write_all(CURRENT)?;
            file.sync_all()?;
        } else {
            file.read_exact(&mut header)?;
        }

        if &header != CURRENT && &header != OLD {
            return Err(InvalidData.into());
        }

        audit.extended = &header == CURRENT;

        let mut entries = Vec::new();
        let mut consumed = 8;
        let mut pending = BTreeMap::<u64, Vec<usize>>::new();

        // Verify the whole chain before executing any command. A checkpoint may
        // cover only controls on its own target since the preceding checkpoint.
        while consumed < size {
            let mut length = [0; 4];

            file.read_exact(&mut length)?;

            let n = match u32::from_le_bytes(length) {
                u32::MAX => {
                    let mut wide = [0; 8];

                    file.read_exact(&mut wide)?;

                    let n = u64::from_le_bytes(wide);

                    if n < u64::from(u32::MAX) {
                        return Err(InvalidData.into());
                    }

                    usize::try_from(n).map_err(|_| InvalidData)?
                }
                n => n as usize,
            };

            let minimum = n.checked_add(audit.overhead(n)).ok_or(InvalidData)?;

            if minimum > audit.remaining || minimum as u64 > size - consumed || minimum > book.budget.limit {
                return Err(InvalidData.into());
            }

            let mut bytes = vec![0; n];
            let mut result = [0; 32];
            let mut check = [0; 32];

            file.read_exact(&mut bytes)?;
            file.read_exact(&mut result)?;

            let mut meta = [0; EXTRA];

            if audit.extended {
                file.read_exact(&mut meta)?;
            }

            let growth = usize::try_from(u64::from_le_bytes(meta[..8].try_into().unwrap())).map_err(|_| InvalidData)?;
            let len = u32::from_le_bytes(meta[8..].try_into().unwrap()) as usize;

            let total = minimum.checked_add(len).ok_or(InvalidData)?;

            if total > audit.remaining
                || total as u64 > size - consumed
                || total
                    > book
                        .budget
                        .limit
                        .saturating_sub(usize::try_from(consumed).map_err(|_| InvalidData)?)
            {
                return Err(InvalidData.into());
            }

            let mut image = vec![0; len];

            file.read_exact(&mut image)?;
            file.read_exact(&mut check)?;

            let suffix = if audit.extended {
                &meta[..]
            } else {
                &[]
            };

            if checksum(&audit.last, &bytes, &result, suffix, &image) != check {
                return Err(InvalidData.into());
            }

            let (retry, command) = decode(&bytes)?;

            let index = entries.len();

            entries.push(Record { result, image, growth, skip: false });

            match command {
                Command::Control { target, .. } => {
                    let controls = pending.entry(target.run).or_default();

                    // Rebuild every retry receipt. No covered command can depend on
                    // an earlier skipped command before the image has been installed.
                    if retry.is_some() {
                        controls.clear();
                    } else {
                        controls.push(index);
                    }
                }
                Command::Checkpoint { target, .. } => {
                    if let Some(controls) = pending.remove(&target.run)
                        && len != 0
                    {
                        for i in controls {
                            entries[i].skip = true;
                        }
                    }
                }
                _ if len != 0 => return Err(InvalidData.into()),
                _ => {}
            }

            consumed += total as u64;
            audit.accept(bytes, check, len);
        }

        for (offset, record) in entries.into_iter().enumerate() {
            let bytes = &audit.records[offset];

            let (id, command) = decode(bytes)?;

            let recovery = if record.skip {
                audit.recovered += 1;

                Recovery::Covered(record.growth)
            } else if audit.extended && matches!(command, Command::Control { .. }) {
                Recovery::Replay(record.growth)
            } else if record.image.is_empty() {
                Recovery::Execute
            } else {
                Recovery::Image(record.image)
            };

            let answer = book.apply(command, bytes, recovery).map_err(|_| InvalidData)?;

            if !record.skip && fingerprint(&answer) != record.result {
                return Err(InvalidData.into());
            }

            if let Some(key) = id
                && audit.receipts.insert(key, (offset, answer)).is_some()
            {
                return Err(InvalidData.into());
            }
        }

        audit.file = Some(file);

        Ok(audit)
    }
}

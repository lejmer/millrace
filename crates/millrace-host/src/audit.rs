//! The replay log remains authoritative. Version two adds a verified
//! economic image at eligible checkpoints without dropping the command history.
mod recover;

use crate::{Reply, fail};
use millrace_protocol::host::Command;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Write};

const OLD: &[u8; 8] = b"MRLOG001";
const CURRENT: &[u8; 8] = b"MRLOG002";
const BASE: usize = 68;
const EXTRA: usize = 12;

pub struct Audit {
    file: Option<File>,
    extended: bool,
    records: Vec<Vec<u8>>,
    receipts: BTreeMap<String, (usize, Value)>,
    remaining: usize,
    last: [u8; 32],
    pub fenced: bool,
    pub recovered: usize,
}

fn checksum(previous: &[u8; 32], command: &[u8], result: &[u8], header: &[u8], image: &[u8]) -> [u8; 32] {
    Sha256::new()
        .chain_update(previous)
        .chain_update(command)
        .chain_update(result)
        .chain_update(header)
        .chain_update(image)
        .finalize()
        .into()
}

pub(crate) fn fingerprint(value: &Value) -> [u8; 32] {
    let mut hash = Sha256::new();

    serde_json::to_writer(&mut hash, value).expect("JSON value");

    hash.finalize().into()
}

pub fn encode(retry: Option<&str>, c: &Command) -> Reply<Vec<u8>> {
    let result = if let Some(id) = retry {
        if id.is_empty() {
            return Err(fail("retry"));
        }

        serde_json::to_vec(&(id, c))
    } else {
        serde_json::to_vec(c)
    };

    result.map_err(|_| fail("encode"))
}

impl Audit {
    pub fn known(&self, id: &str) -> bool {
        self.receipts.contains_key(id)
    }

    pub fn retry(&self, id: &str, bytes: &[u8]) -> Reply<Option<Value>> {
        if let Some((offset, answer)) = self.receipts.get(id) {
            if self.records[*offset] != bytes {
                return Err(fail("retry_conflict"));
            }

            return Ok(Some(answer.clone()));
        }

        Ok(None)
    }

    fn overhead(&self, n: usize) -> usize {
        BASE + if n >= u32::MAX as usize {
            8
        } else {
            0
        } + if self.extended {
            EXTRA
        } else {
            0
        }
    }

    fn accept(&mut self, bytes: Vec<u8>, check: [u8; 32], extra: usize) {
        self.remaining -= bytes.len() + self.overhead(bytes.len()) + extra;
        self.records.push(bytes);
        self.last = check;
    }

    pub fn reserve(&self, bytes: &[u8]) -> Reply<()> {
        if bytes.len() + self.overhead(bytes.len()) > self.remaining {
            return Err(fail("audit_full"));
        }

        Ok(())
    }

    pub fn commit(
        &mut self,
        bytes: Vec<u8>,
        id: Option<String>,
        value: &Value,
        growth: usize,
        anchor: &[u8],
    ) -> Reply<()> {
        // Embedded images only accelerate recovery. Larger checkpoints
        // remain reproducible from the authoritative commands.
        let image = if self.extended
            && u32::try_from(anchor.len()).is_ok()
            && anchor.len() <= self.remaining - bytes.len() - self.overhead(bytes.len())
        {
            anchor
        } else {
            &[]
        };

        let mut meta = [0; EXTRA];

        meta[..8].copy_from_slice(&(growth as u64).to_le_bytes());
        meta[8..].copy_from_slice(&(image.len() as u32).to_le_bytes());

        let header = if self.extended {
            &meta[..]
        } else {
            &[]
        };

        let result = fingerprint(value);
        let check = checksum(&self.last, &bytes, &result, header, image);

        if let Some(file) = &mut self.file {
            self.fenced = true;

            let mut append = || -> io::Result<()> {
                let n = u32::try_from(bytes.len()).unwrap_or(u32::MAX);

                file.write_all(&n.to_le_bytes())?;

                if n == u32::MAX {
                    file.write_all(&(bytes.len() as u64).to_le_bytes())?;
                }

                file.write_all(&bytes)?;
                file.write_all(&result)?;
                file.write_all(header)?;
                file.write_all(image)?;
                file.write_all(&check)?;

                file.sync_all()
            };

            append().map_err(|_| fail("storage"))?;
            self.fenced = false;
        }

        if let Some(key) = id {
            self.receipts.insert(key, (self.records.len(), value.clone()));
        }

        self.accept(bytes, check, image.len());

        Ok(())
    }

    pub fn read(&self, offset: usize) -> Reply {
        let bytes = self.records.get(offset).ok_or_else(|| fail("range"))?;
        let mut command: Value = serde_json::from_slice(bytes).map_err(|_| fail("storage"))?;
        let mut reply = json!({"offset":offset,"total":self.records.len()});

        if command.is_array() {
            reply["retry"] = command[0].take();
            command = command[1].take();
        }

        reply["command"] = command;

        Ok(reply)
    }

    pub fn len(&self) -> usize {
        self.records.len()
    }
}

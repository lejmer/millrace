//! Single writer. A reply is visible only after the accepted command and
//! its result fingerprint have reached the store. A failed write fences
//! the host, so partially advanced state cannot leak on a subsequent read.
use crate::{Reply, fail};
use millrace_protocol::host::FRAME;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::Path;

const HEADER: &[u8; 8] = b"MRLOG001";
const OVERHEAD: usize = 68;

pub struct Audit {
    file: Option<File>,
    records: Vec<Vec<u8>>,
    remaining: usize,
    last: [u8; 32],
    pub fenced: bool,
}

fn hash(previous: &[u8; 32], command: &[u8], result: &[u8]) -> [u8; 32] {
    Sha256::new()
        .chain_update(previous)
        .chain_update(command)
        .chain_update(result)
        .finalize()
        .into()
}

pub(crate) fn fingerprint(value: &Value) -> [u8; 32] {
    let mut hash = Sha256::new();

    serde_json::to_writer(&mut hash, value).expect("JSON value");

    hash.finalize().into()
}

impl Audit {
    pub fn open(path: Option<&Path>, capacity: usize, mut replay: impl FnMut(&[u8]) -> Reply) -> io::Result<Self> {
        let mut audit = Self {
            file: None,
            records: vec![],
            remaining: capacity,
            last: [0; 32],
            fenced: false,
        };

        let Some(path) = path else {
            return Ok(audit);
        };

        let mut file = OpenOptions::new().read(true).append(true).create(true).open(path)?;

        file.try_lock()?;

        let size = file.metadata()?.len();

        if size == 0 {
            file.write_all(HEADER)?;
            file.sync_all()?;
        } else {
            let mut header = [0; 8];

            file.read_exact(&mut header)?;

            if &header != HEADER {
                return Err(io::ErrorKind::InvalidData.into());
            }

            let mut consumed = 8;

            while consumed < size {
                let mut length = [0; 4];

                file.read_exact(&mut length)?;

                let n = u32::from_le_bytes(length) as usize;

                if n > FRAME || n + OVERHEAD > audit.remaining {
                    return Err(io::ErrorKind::InvalidData.into());
                }

                let mut command = vec![0; n];
                let mut result = [0; 32];
                let mut check = [0; 32];

                file.read_exact(&mut command)?;
                file.read_exact(&mut result)?;
                file.read_exact(&mut check)?;

                if hash(&audit.last, &command, &result) != check {
                    return Err(io::ErrorKind::InvalidData.into());
                }

                let value = replay(&command).map_err(|_| io::ErrorKind::InvalidData)?;

                if fingerprint(&value) != result {
                    return Err(io::ErrorKind::InvalidData.into());
                }

                audit.accept(command, check);
                consumed += (n + OVERHEAD) as u64;
            }
        }

        audit.file = Some(file);

        Ok(audit)
    }

    fn accept(&mut self, bytes: Vec<u8>, check: [u8; 32]) {
        self.remaining -= bytes.len() + OVERHEAD;
        self.records.push(bytes);
        self.last = check;
    }

    pub fn reserve(&self, bytes: &[u8]) -> Reply<()> {
        if bytes.len() > FRAME || bytes.len() + OVERHEAD > self.remaining {
            return Err(fail("audit_full"));
        }

        Ok(())
    }

    pub fn commit(&mut self, bytes: Vec<u8>, value: &Value) -> Reply<()> {
        let result = fingerprint(value);
        let check = hash(&self.last, &bytes, &result);

        if let Some(file) = &mut self.file {
            self.fenced = true;

            let mut append = || -> io::Result<()> {
                file.write_all(&(bytes.len() as u32).to_le_bytes())?;
                file.write_all(&bytes)?;
                file.write_all(&result)?;
                file.write_all(&check)?;

                file.sync_all()
            };

            append().map_err(|_| fail("storage"))?;
            self.fenced = false;
        }

        self.accept(bytes, check);

        Ok(())
    }

    pub fn read(&self, offset: usize) -> Reply {
        let bytes = self.records.get(offset).ok_or_else(|| fail("range"))?;
        let command: Value = serde_json::from_slice(bytes).map_err(|_| fail("storage"))?;

        Ok(json!({"offset":offset,"total":self.records.len(),"command":command}))
    }

    pub fn len(&self) -> usize {
        self.records.len()
    }
}

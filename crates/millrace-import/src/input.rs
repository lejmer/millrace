//! Content-verified random access. Every returned byte belongs to the
//! digest recorded during admission, including after a concurrent rewrite.
use super::{Batch, Bytes, Cancellation, Error, Limits, Mapping, Reader, Snapshot, projection_hash};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::{Arc, Mutex};

const BLOCK: usize = 256 * 1024;
const MAX_REQUEST: usize = 64 * 1024 * 1024;

#[derive(Clone)]
pub struct Input(Storage);

#[derive(Clone)]
enum Storage {
    Memory(Bytes),
    Indexed(Arc<Index>),
}

struct Index {
    length: usize,
    blocks: Vec<[u8; 32]>,
    state: Mutex<State>,
}

struct State {
    file: File,
    cached: Option<(usize, Bytes)>,
}

impl From<Bytes> for Input {
    fn from(bytes: Bytes) -> Self {
        Self(Storage::Memory(bytes))
    }
}

impl Index {
    fn block(&self, number: usize) -> io::Result<Bytes> {
        let mut state = self.state.lock().map_err(|_| io::ErrorKind::Other)?;

        if let Some((id, data)) = &state.cached
            && *id == number
        {
            return Ok(data.clone());
        }

        let start = number * BLOCK;
        let mut buf = vec![0; BLOCK.min(self.length - start)];

        state.file.seek(SeekFrom::Start(start as u64))?;
        state.file.read_exact(&mut buf)?;

        let digest: [u8; 32] = Sha256::digest(&buf).into();

        if digest != self.blocks[number] {
            return Err(io::ErrorKind::InvalidData.into());
        }

        let bytes = Bytes::from(buf);

        state.cached = Some((number, bytes.clone()));

        Ok(bytes)
    }
}

impl Input {
    pub fn length(&self) -> usize {
        match &self.0 {
            Storage::Memory(bytes) => bytes.len(),
            Storage::Indexed(index) => index.length,
        }
    }

    fn chunk(&self, offset: usize) -> io::Result<Bytes> {
        if offset >= self.length() {
            return Ok(Bytes::new());
        }

        match &self.0 {
            Storage::Memory(bytes) => Ok(bytes.slice(offset..)),
            Storage::Indexed(index) => Ok(index.block(offset / BLOCK)?.slice(offset % BLOCK..)),
        }
    }

    pub fn bytes(&self, start: u64, len: usize) -> io::Result<Bytes> {
        let offset = usize::try_from(start).map_err(|_| io::ErrorKind::InvalidInput)?;

        if offset > self.length() || len > self.length() - offset || len > MAX_REQUEST {
            return Err(io::ErrorKind::InvalidInput.into());
        }

        let first = self.chunk(offset)?;

        if len <= first.len() {
            return Ok(first.slice(..len));
        }

        let mut buf = Vec::new();

        buf.try_reserve_exact(len).map_err(|_| io::ErrorKind::OutOfMemory)?;
        buf.extend_from_slice(&first);

        while buf.len() < len {
            let bytes = self.chunk(offset + buf.len())?;

            buf.extend_from_slice(&bytes[..bytes.len().min(len - buf.len())]);
        }

        Ok(buf.into())
    }

    pub fn reader(&self, start: u64) -> io::Result<Cursor> {
        let offset = usize::try_from(start).map_err(|_| io::ErrorKind::InvalidInput)?;

        if offset > self.length() {
            return Err(io::ErrorKind::InvalidInput.into());
        }

        Ok(Cursor { input: self.clone(), offset, current: Bytes::new() })
    }
}

pub struct Cursor {
    input: Input,
    offset: usize,
    current: Bytes,
}

impl Read for Cursor {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }

        if self.current.is_empty() {
            self.current = self.input.chunk(self.offset)?;
        }

        let count = buf.len().min(self.current.len());

        buf[..count].copy_from_slice(&self.current[..count]);
        self.current = self.current.slice(count..);
        self.offset += count;

        Ok(count)
    }
}

pub fn load_indexed(
    mut file: File,
    reader: &dyn Reader,
    mapping: &Mapping,
    limits: Limits,
    stop: &dyn Cancellation,
) -> Result<Snapshot, Error> {
    stop.check()?;

    let length = usize::try_from(file.metadata()?.len()).map_err(|_| Error::Budget)?;

    if length > limits.bytes {
        return Err(Error::Budget);
    }

    let mut batch = Batch::new(mapping, limits)?;
    let mut hash = projection_hash(mapping, b'F', &reader.identity());
    let mut blocks = Vec::new();

    blocks.try_reserve_exact(length.div_ceil(BLOCK)).map_err(|_| Error::Budget)?;

    file.rewind()?;

    let mut scratch = vec![0u8; BLOCK.min(length)];

    for start in (0..length).step_by(BLOCK) {
        stop.check()?;

        let buf = &mut scratch[..BLOCK.min(length - start)];

        file.read_exact(buf)?;
        hash.update(&*buf);
        blocks.push(Sha256::digest(&*buf).into());
    }

    drop(scratch);

    if file.metadata()?.len() != length as u64 {
        return Err(Error::Changed);
    }

    let input = Input(Storage::Indexed(Arc::new(Index {
        length,
        blocks,
        state: Mutex::new(State { file, cached: None }),
    })));

    reader.decode(input, &mut batch, stop)?;

    batch.finish(hash.finalize().into(), stop)
}

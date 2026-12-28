use millrace_import::{Bytes, Cursor, Input};
use parquet::{
    errors::Result,
    file::reader::{ChunkReader, Length},
};

pub(super) struct Source(pub Input);

impl Length for Source {
    fn len(&self) -> u64 {
        self.0.length() as u64
    }
}

impl ChunkReader for Source {
    type T = Cursor;

    fn get_read(&self, start: u64) -> Result<Cursor> {
        Ok(self.0.reader(start)?)
    }

    fn get_bytes(&self, start: u64, length: usize) -> Result<Bytes> {
        Ok(self.0.bytes(start, length)?)
    }
}

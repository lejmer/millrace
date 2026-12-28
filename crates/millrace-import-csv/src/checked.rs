//! Guard the permissive CSV decoder at its existing buffered read boundary.
//! Bound a single logical record, including ignored columns and quoted lines.
use crate::Csv;
use millrace_base::Cancellation;
use millrace_import::{Cursor, Error, Input};
use std::io::{self, Read};

const MAX_RECORD: usize = 8 << 20;
const MAX_COLUMNS: usize = 65_536;

#[derive(Clone, Copy, PartialEq)]
enum State {
    Start,
    Bare,
    Quoted,
    Closing,
}

pub(super) struct Checked<'a> {
    dialect: &'a Csv,
    stop: &'a dyn Cancellation,
    cursor: Cursor,
    state: State,
    record: usize,
    column: usize,
    length: usize,
    failure: Option<Error>,
}

impl<'a> Checked<'a> {
    pub fn new(input: Input, dialect: &'a Csv, stop: &'a dyn Cancellation) -> Result<Self, Error> {
        let bom = input.length() >= 3 && &input.bytes(0, 3)?[..] == b"\xef\xbb\xbf";

        Ok(Self {
            cursor: input.reader(if bom {
                3
            } else {
                0
            })?,
            dialect,
            stop,
            state: State::Start,
            column: 0,
            record: 0,
            length: 0,
            failure: None,
        })
    }

    pub fn failure(&mut self) -> Error {
        self.failure.take().unwrap_or(Error::Format)
    }

    fn malformed(&self) -> Error {
        Error::Malformed { record: self.record, column: self.column }
    }

    fn validate(&mut self, bytes: &[u8]) -> Result<(), Error> {
        if bytes.is_empty() && self.state == State::Quoted {
            return Err(self.malformed());
        }

        for &b in bytes {
            if self.state != State::Quoted && matches!(b, b'\r' | b'\n') {
                self.record += usize::from(self.length != 0);
                self.length = 0;
                self.column = 0;
                self.state = State::Start;
                continue;
            }

            self.length += 1;

            if self.length > MAX_RECORD {
                return Err(Error::Budget);
            }

            self.state = if b == self.dialect.quote {
                match self.state {
                    State::Start | State::Closing => State::Quoted,
                    State::Bare => return Err(self.malformed()),
                    State::Quoted => State::Closing,
                }
            } else if self.state == State::Quoted {
                State::Quoted
            } else if b == self.dialect.delimiter {
                self.column += 1;

                if self.column >= MAX_COLUMNS {
                    return Err(Error::Budget);
                }

                State::Start
            } else if self.state == State::Closing {
                return Err(self.malformed());
            } else {
                State::Bare
            };
        }

        Ok(())
    }
}

impl Read for Checked<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }

        let n = self.cursor.read(buf)?;

        if let Err(e) = self.stop.check().map_err(Error::from).and_then(|()| self.validate(&buf[..n])) {
            self.failure = Some(e);

            return Err(io::ErrorKind::InvalidData.into());
        }

        Ok(n)
    }
}

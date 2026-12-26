//! One-shot v1 result envelope. Serialize borrowed observations directly
//! to either destination, including arrays and large sets of plan steps.
use super::{VERSION, line};
use serde::Serialize;
use std::io::{self, Write};

pub struct Stream {
    lines: bool,
    first: bool,
}

impl Stream {
    pub fn new(lines: bool) -> Self {
        Self { lines, first: true }
    }

    pub fn begin(&self, out: &mut impl Write, command: &str, metadata: &impl Serialize) -> io::Result<()> {
        if self.lines {
            #[derive(Serialize)]
            struct Start<'a, T> {
                v: u32,
                event: &'a str,
                metadata: T,
            }

            line(out, &Start { v: VERSION, event: command, metadata })
        } else {
            write!(out, "{{\"v\":{VERSION},\"command\":")?;
            serde_json::to_writer(&mut *out, command)?;
            out.write_all(b",\"metadata\":")?;
            serde_json::to_writer(&mut *out, metadata)?;

            out.write_all(b",\"items\":[")
        }
    }

    pub fn emit(&mut self, out: &mut impl Write, item: impl Serialize) -> io::Result<()> {
        self.emit_buffered(out, item)?;

        if self.lines {
            out.flush()?;
        }

        Ok(())
    }

    /// Retained observations can share a buffered write. Flush live
    /// observations immediately via emit, and always flush lifecycle frames.
    pub fn emit_buffered(&mut self, out: &mut impl Write, item: impl Serialize) -> io::Result<()> {
        if self.lines {
            #[derive(Serialize)]
            struct Record<T> {
                v: u32,
                event: &'static str,
                item: T,
            }

            serde_json::to_writer(&mut *out, &Record { v: VERSION, event: "result", item })?;

            out.write_all(b"\n")
        } else {
            if !self.first {
                out.write_all(b",")?;
            }

            self.first = false;

            serde_json::to_writer(out, &item).map_err(io::Error::other)
        }
    }

    pub fn finish(self, out: &mut impl Write, result: impl Serialize) -> io::Result<()> {
        if self.lines {
            #[derive(Serialize)]
            struct End<T> {
                v: u32,
                event: &'static str,
                summary: T,
            }

            line(out, &End { v: VERSION, event: "summary", summary: result })
        } else {
            out.write_all(b"],\"summary\":")?;
            serde_json::to_writer(&mut *out, &result)?;

            out.write_all(b"}\n")
        }
    }
}

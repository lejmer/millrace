//! One-shot v1 result envelope. Serialize borrowed observations directly
//! to either destination, including arrays and large sets of plan steps.
use super::{VERSION, line};
use serde::Serialize;
use serde_json::{Value, json};
use std::io::{self, Write};

pub struct Stream {
    lines: bool,
    first: bool,
}

impl Stream {
    pub fn new(lines: bool) -> Self {
        Self { lines, first: true }
    }

    pub fn begin(&self, out: &mut impl Write, command: &str, metadata: &Value) -> io::Result<()> {
        if self.lines {
            line(out, &json!({"v":VERSION,"event":command,"metadata":metadata}))
        } else {
            write!(
                out,
                "{{\"v\":{VERSION},\"command\":\"{command}\",\"metadata\":{metadata},\"items\":["
            )
        }
    }

    pub fn emit(&mut self, out: &mut impl Write, item: impl Serialize) -> io::Result<()> {
        if self.lines {
            #[derive(Serialize)]
            struct Record<T> {
                v: u32,
                event: &'static str,
                item: T,
            }

            line(out, &Record { v: VERSION, event: "result", item })
        } else {
            if !self.first {
                out.write_all(b",")?;
            }

            self.first = false;

            serde_json::to_writer(out, &item).map_err(io::Error::other)
        }
    }

    pub fn finish(self, out: &mut impl Write, result: Value) -> io::Result<()> {
        if self.lines {
            line(out, &json!({"v":VERSION,"event":"summary","summary":result}))
        } else {
            writeln!(out, "],\"summary\":{result}}}")
        }
    }
}

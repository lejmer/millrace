//! Typed request writer shared by embedded and separate-process clients.
use super::{Command, FRAME, VERSION};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::{self, BufRead, Write};

/// A bearer capability. Intentionally omit Debug and public field access.
#[derive(Deserialize)]
pub struct Client {
    v: u32,
    session: u64,
    key: String,
}

#[derive(Serialize)]
struct Frame<'a> {
    v: u32,
    session: u64,
    key: &'a str,
    command: &'a Command,
    #[serde(skip_serializing_if = "Option::is_none")]
    retry: Option<&'a str>,
}

fn receive(input: &mut impl BufRead) -> io::Result<Value> {
    let mut line = Vec::new();

    input.read_until(b'\n', &mut line)?;

    if line.pop() != Some(b'\n') {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }

    serde_json::from_slice(&line).map_err(io::Error::other)
}

impl Client {
    pub fn connect(input: &mut impl BufRead) -> io::Result<Self> {
        Self::from_grant(receive(input)?)
    }

    pub fn from_grant(grant: Value) -> io::Result<Self> {
        let client: Self = serde_json::from_value(grant).map_err(io::Error::other)?;

        if client.v != VERSION || client.key.len() != 64 {
            return Err(io::ErrorKind::InvalidData.into());
        }

        Ok(client)
    }

    pub fn invoke(&self, command: &Command, exchange: impl FnOnce(&[u8]) -> io::Result<Value>) -> io::Result<Value> {
        self.invoke_with_retry(command, None, exchange)
    }

    /// Reuse an ID only for a retransmission of the same audited command.
    pub fn invoke_with_retry(
        &self,
        command: &Command,
        retry: Option<&str>,
        exchange: impl FnOnce(&[u8]) -> io::Result<Value>,
    ) -> io::Result<Value> {
        let frame = Frame {
            retry,
            v: self.v,
            session: self.session,
            key: &self.key,
            command,
        };

        let bytes = serde_json::to_vec(&frame).map_err(io::Error::other)?;

        if bytes.len() >= FRAME {
            return Err(io::ErrorKind::InvalidInput.into());
        }

        let mut reply = exchange(&bytes)?;

        if reply["v"] != VERSION || reply.get("error").is_some() == reply.get("ok").is_some() {
            return Err(io::ErrorKind::InvalidData.into());
        }

        if let Some(error) = reply.get("error") {
            return Err(io::Error::other(error.to_string()));
        }

        Ok(reply["ok"].take())
    }

    pub fn call(&self, command: &Command, input: &mut impl BufRead, output: &mut impl Write) -> io::Result<Value> {
        self.call_with_retry(command, None, input, output)
    }

    pub fn call_with_retry(
        &self,
        command: &Command,
        retry: Option<&str>,
        input: &mut impl BufRead,
        output: &mut impl Write,
    ) -> io::Result<Value> {
        self.invoke_with_retry(command, retry, |bytes| {
            output.write_all(bytes)?;
            output.write_all(b"\n")?;
            output.flush()?;

            receive(input)
        })
    }
}

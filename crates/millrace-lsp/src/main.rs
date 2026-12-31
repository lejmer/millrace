//! Language Server Protocol over standard input and output.
mod server;

use serde_json::Value;
use std::io::{self, BufRead, Read, Write};

fn read_message(input: &mut impl BufRead) -> io::Result<Option<Value>> {
    let mut started = false;
    let mut length = None;

    loop {
        let mut line = String::new();

        if input.read_line(&mut line)? == 0 {
            return if !started {
                Ok(None)
            } else {
                Err(io::ErrorKind::UnexpectedEof.into())
            };
        }

        started = true;

        if !line.ends_with('\n') {
            return Err(io::ErrorKind::InvalidData.into());
        }

        if line.trim().is_empty() {
            break;
        }

        if let Some((name, n)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            if length.is_some() {
                return Err(io::ErrorKind::InvalidData.into());
            }

            length = Some(n.trim().parse::<usize>().map_err(|_| io::ErrorKind::InvalidData)?)
        }
    }

    let length = length.ok_or(io::ErrorKind::InvalidData)?;
    let mut bytes = Vec::new();

    if input.take(length as u64).read_to_end(&mut bytes)? != length {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }

    Ok(Some(serde_json::from_slice(&bytes)?))
}

fn send(value: Value) -> io::Result<()> {
    let raw = serde_json::to_vec(&value)?;
    let mut out = io::stdout().lock();

    write!(out, "Content-Length: {}\r\n\r\n", raw.len())?;
    out.write_all(&raw)?;

    out.flush()
}

fn main() -> io::Result<()> {
    let mut input = io::stdin().lock();
    let mut state = server::Server::default();

    while let Some(message) = read_message(&mut input)? {
        if !state.handle(message)? {
            break;
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_budget_resets_at_each_message() {
        let input = "Content-Length: 2\r\n\r\n{}".repeat(500);
        let mut reader = input.as_bytes();

        for _ in 0..500 {
            assert_eq!(read_message(&mut reader).unwrap(), Some(serde_json::json!({})));
        }

        assert!(read_message(&mut reader).unwrap().is_none());
    }

    #[test]
    fn accept_long_complete_headers_and_reject_ambiguous_or_incomplete_frames() {
        let complete = "X: header\r\n".repeat(900) + "Content-Length: 2\r\n\r\n{}";

        assert_eq!(read_message(&mut complete.as_bytes()).unwrap(), Some(serde_json::json!({})));

        for input in [
            "Content-Length: 2\r\nContent-Length: 2\r\n\r\n{}".to_owned(),
            "Content-Length: 2\r\n".to_owned(),
            "Content-Length: 67108865\r\n\r\n{}".to_owned(),
        ] {
            assert!(read_message(&mut input.as_bytes()).is_err());
        }
    }
}

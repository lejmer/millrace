//! Language Server Protocol over standard input and output.
mod server;
use serde_json::Value;
use std::io::{self, BufRead, Write};

fn read_message(input: &mut impl BufRead) -> io::Result<Option<Value>> {
    let mut length = None;
    loop {
        let mut line = String::new();
        if input.read_line(&mut line)? == 0 {
            return Ok(None);
        }
        if line.trim().is_empty() {
            break;
        }
        if let Some((name, n)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = n.trim().parse::<usize>().ok()
        }
    }
    let mut bytes = vec![
        0;
        length
            .filter(|n| *n <= 64 * 1024 * 1024)
            .ok_or(io::ErrorKind::InvalidData)?
    ];
    input.read_exact(&mut bytes)?;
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

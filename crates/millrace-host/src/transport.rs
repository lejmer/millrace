use super::Host;
use millrace_protocol::host::FRAME;
use std::io::{self, BufRead, Write};
use std::path::Path;

/// One private duplex pipe. Closing the pipe drops all ephemeral grants.
pub fn serve(
    path: Option<&Path>,
    bytes: usize,
    lag: usize,
    input: impl BufRead,
    mut output: impl Write,
) -> io::Result<()> {
    let (mut host, hello) = Host::open(path, bytes, lag)?;

    writeln!(output, "{hello}")?;
    output.flush()?;

    let mut reader = input;
    let mut buf = Vec::new();

    loop {
        buf.clear();

        if (&mut reader).take((FRAME + 1) as u64).read_until(b'\n', &mut buf)? == 0 {
            return Ok(());
        }

        if buf.pop() != Some(b'\n') {
            return Err(io::ErrorKind::InvalidData.into());
        }

        let reply = host.request(&buf);

        serde_json::to_writer(&mut output, &reply)?;
        output.write_all(b"\n")?;
        output.flush()?;
    }
}

use std::io::Read;

use super::Host;
use millrace_compilation::CancellationToken;
use millrace_protocol::host::{FRAME, Request};
use serde::Deserialize;
use std::io::{self, BufRead, Read, Write};
use std::path::Path;
use std::sync::mpsc::{self, SyncSender};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cancel<'a> {
    cancel: &'a str,
}

type Work = (Vec<u8>, CancellationToken);

// One outstanding request. A one-use random capability lets the same
// private client interrupt a long read while the authority is busy.
fn read(mut input: impl BufRead, send: SyncSender<Work>) -> io::Result<()> {
    let mut active: Option<(String, CancellationToken)> = None;

    loop {
        let mut buf = Vec::new();

        if (&mut input).take(FRAME as u64).read_until(b'\n', &mut buf)? == 0 {
            return Ok(());
        }

        if buf.pop() != Some(b'\n') {
            return Err(io::ErrorKind::InvalidData.into());
        }

        if let Ok(cancel) = serde_json::from_slice::<Cancel>(&buf) {
            if let Some((id, token)) = &active
                && id == cancel.cancel
            {
                token.cancel();
            }

            continue;
        }

        let token = CancellationToken::default();

        active = serde_json::from_slice::<Request>(&buf)
            .ok()
            .and_then(|r| r.cancel_key)
            .filter(|s| s.len() == 64)
            .map(|key| (key, token.clone()));

        send.send((buf, token)).map_err(|_| io::ErrorKind::BrokenPipe)?;
    }
}

/// Commands remain serial even when the reader accepts a cancellation.
pub fn serve(
    path: Option<&Path>,
    bytes: usize,
    memory: usize,
    lag: usize,
    input: impl BufRead + Send + 'static,
    output: impl Write,
) -> io::Result<()> {
    serve_localized(path, bytes, memory, lag, None, input, output)
}

pub fn serve_localized(
    path: Option<&Path>,
    bytes: usize,
    memory: usize,
    lag: usize,
    labels: Option<millrace_messages::Locale>,
    input: impl BufRead + Send + 'static,
    mut output: impl Write,
) -> io::Result<()> {
    let (mut host, mut hello) = Host::with_budget(path, bytes, lag, memory)?;

    if let Some(locale) = labels {
        host.set_study_locale(locale);
        hello["labels"] = serde_json::json!(locale.client_labels());
    }

    writeln!(output, "{hello}")?;
    output.flush()?;

    let (tx, rx) = mpsc::sync_channel(0);

    let reader = std::thread::Builder::new()
        .name("millrace-input".into())
        .spawn(move || read(input, tx))?;

    let mut reply = Vec::new();

    for (frame, token) in rx {
        host.encode_with_token(&frame, &mut reply, token);
        output.write_all(&reply)?;
        output.write_all(b"\n")?;
        output.flush()?;
    }

    reader.join().map_err(|_| io::ErrorKind::BrokenPipe)?
}

#[cfg(test)]
mod tests {
    use super::*;
    use millrace_base::Cancellation;
    use serde_json::json;

    #[test]
    fn only_the_current_capability_cancels_and_notifications_have_no_reply() {
        let a = "a".repeat(64);
        let b = "b".repeat(64);
        let frame = |key: &str| json!({"v":1,"session":1,"key":"owner","command":{"op":"list"},"cancel_key":key});

        let lines = [
            frame(&a),
            json!({"cancel":b}),
            frame(&b),
            json!({"cancel":a}),
            json!({"cancel":b}),
        ];

        let mut input = Vec::new();

        for line in lines {
            writeln!(input, "{line}").unwrap();
        }

        let (sender, receiver) = mpsc::sync_channel(5);

        read(input.as_slice(), sender).unwrap();

        let states: Vec<_> = receiver.into_iter().map(|(_, token)| token.cancelled()).collect();

        assert_eq!(states, [false, true]);
    }
}

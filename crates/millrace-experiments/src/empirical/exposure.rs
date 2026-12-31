//! Serialise disclosure decisions independently of run and checkpoint state.
//! Each namespace is one externally identified outcome series. A revision
//! of the same event cannot restore eligibility.
use super::Dataset;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::OpenOptions;
use std::io::{self, Read, Write};
use std::path::Path;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Registration {
    pub series: String,
    pub protocol: String,
    pub authority: String,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(into = "&'static str")]
pub enum Disclosure {
    Untracked,
    Registered,
    Reused,
}

impl From<Disclosure> for &'static str {
    fn from(value: Disclosure) -> Self {
        match value {
            Disclosure::Registered => "registered",
            Disclosure::Untracked => "untracked",
            Disclosure::Reused => "reused",
        }
    }
}

fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

/// Reserve the entire family before evaluating any protected label.
/// Training labels count as prior exposure for a subsequent holdout.
/// A byte-identical replay returns the original classification.
pub fn reserve(
    root: &Path,
    registration: &Registration,
    dataset: &Dataset,
    observer: u64,
    request: [u8; 32],
) -> io::Result<Disclosure> {
    if [
        &registration.series,
        &registration.protocol,
        &registration.authority,
    ]
    .iter()
    .any(|name| name.trim().is_empty())
        || dataset.decisions.last().and_then(|t| t.checked_add(dataset.horizon)).is_none()
        || dataset.horizon == 0
        || dataset.decisions.windows(2).any(|p| p[0] >= p[1])
    {
        return Err(invalid());
    }

    let series = Sha256::digest(registration.series.as_bytes());
    let path = root.join(format!("{series:x}.history"));
    let mut file = OpenOptions::new().create(true).read(true).append(true).open(path)?;

    file.lock()?;

    let mut status = Disclosure::Registered;
    let mut remaining = file.metadata()?.len();

    let mut reader = io::BufReader::new(&file);
    let mut replay = None;

    while remaining > 0 {
        let header = read::<49>(&mut reader)?;
        let count = u64::from_le_bytes(header[40..48].try_into().unwrap());
        let bytes = count.checked_mul(8).and_then(|n| n.checked_add(81)).ok_or_else(invalid)?;

        remaining = remaining.checked_sub(bytes).ok_or_else(invalid)?;

        let mut digest = Sha256::new().chain_update(header);
        let mut next = dataset.decisions.partition_point(|&t| t < dataset.split);

        for _ in 0..count {
            let bytes = read::<8>(&mut reader)?;

            digest.update(bytes);

            let event = u64::from_le_bytes(bytes);

            while let Some(&decision) = dataset.decisions.get(next) {
                let end = decision.checked_add(dataset.horizon).ok_or_else(invalid)?;

                if end >= event {
                    if end == event {
                        status = Disclosure::Reused;
                    }

                    break;
                }

                next += 1;
            }
        }

        if read::<32>(&mut reader)? != <[u8; 32]>::from(digest.finalize()) {
            return Err(invalid());
        }

        if header[..32] == request && header[32..40] == observer.to_le_bytes() {
            replay = Some(match header[48] {
                0 => Disclosure::Registered,
                1 => Disclosure::Reused,
                _ => return Err(invalid()),
            });
        }
    }

    if let Some(prior) = replay {
        return Ok(prior);
    }

    let mut digest = Sha256::new();
    let mut out = io::BufWriter::new(&mut file);

    let mut append = |bytes: &[u8]| {
        digest.update(bytes);

        out.write_all(bytes)
    };

    append(&request)?;
    append(&observer.to_le_bytes())?;
    append(&(dataset.decisions.len() as u64).to_le_bytes())?;
    append(&[u8::from(status == Disclosure::Reused)])?;

    for &decision in &dataset.decisions {
        append(&decision.checked_add(dataset.horizon).ok_or_else(invalid)?.to_le_bytes())?;
    }

    out.write_all(&digest.finalize())?;
    out.flush()?;
    out.get_ref().sync_all()?;

    Ok(status)
}

fn read<const N: usize>(file: &mut impl Read) -> io::Result<[u8; N]> {
    let mut bytes = [0; N];

    file.read_exact(&mut bytes)?;

    Ok(bytes)
}

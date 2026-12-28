//! Explicit, ephemeral attachments for a private interactive evaluation.
//! The caller supplies complete bytes by logical name. No path is resolved.
use super::{Cancellation, Cow, E, Error, Issue, Limits, Producer, Study, decode, resolve};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const MAX_BYTES: usize = 3 << 20;
const MAX_INPUTS: usize = 8;
const MAX_LOOKUPS: usize = 32;

pub(crate) fn attached<'a>(
    study: &'a Study,
    parts: Vec<(String, String)>,
    stop: &dyn Cancellation,
) -> Result<(Cow<'a, Study>, Option<Value>), Issue> {
    let issue = |kind| Issue::new(study.site, kind);

    let lookups = study
        .producers
        .values()
        .filter(|(p, _)| matches!(p, Producer::Observation { .. }))
        .count();

    if parts.len() > MAX_INPUTS || lookups > MAX_LOOKUPS {
        return Err(issue(E::ResourceLimit));
    }

    if parts.is_empty() || lookups == 0 {
        return Err(issue(E::Missing));
    }

    let mut budget = MAX_BYTES;
    let mut files = BTreeMap::new();

    for (name, hex) in parts {
        if !hex.len().is_multiple_of(2) || !hex.as_bytes().iter().all(u8::is_ascii_hexdigit) {
            return Err(issue(E::Domain));
        }

        budget = budget.checked_sub(hex.len() / 2).ok_or_else(|| issue(E::ResourceLimit))?;

        if files.insert(name, hex).is_some() {
            return Err(issue(E::Duplicate));
        }
    }

    let count = files.len();

    let prepared = resolve(study, |source, events| {
        let hex = files
            .remove(source.name.as_ref())
            .ok_or_else(|| Issue::new(source.site, E::Missing))?;

        decode(source, events, |format, mapping, limits| {
            let mut bytes = Vec::with_capacity(hex.len() / 2);

            for i in (0..hex.len()).step_by(2) {
                if i % 65536 == 0 {
                    stop.check()?;
                }

                let byte = u8::from_str_radix(&hex[i..i + 2], 16).map_err(|_| Error::Capability)?;

                bytes.push(byte);
            }

            let limits = Limits {
                bytes: MAX_BYTES,
                rows: 32768 / count,
                cells: 262144 / count,
                ..limits
            };

            millrace_import::load(bytes.as_slice(), format.reader(), mapping, limits, stop)
        })
    })?;

    if !files.is_empty() {
        return Err(issue(E::Unknown));
    }

    let mut summaries = Vec::with_capacity(lookups);

    for (port, (producer, _)) in &prepared.producers {
        if let Producer::Observation { query, evidence: Some(selected) } = producer {
            summaries.push(json!({
                "port":port.0,
                "source":query.source.name.as_ref(),
                "known_at":query.decision,
                "snapshot":selected.fingerprint,
                "reads":selected.observations.len(),
            }));
        }
    }

    Ok((prepared, Some(Value::Array(summaries))))
}

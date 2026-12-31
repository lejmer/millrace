//! Evidence for a frozen transformation or calibration of a threshold study.
//! Resolve only the ancestry of active premises. A fit is read at its own
//! cutoff, never at the later time at which its predictions are scored.
use super::{Dataset, Failure, Series};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fit {
    pub method: String,
    pub frozen: u64,
    pub inputs: Vec<Input>,
    #[serde(default)]
    pub parents: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub decision: u64,
    pub feature_revision: u64,
    pub label_revision: Option<u64>,
}

/// A precomputed feature consumes its fitted transform at decision time.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeatureFit {
    pub decision: u64,
    pub revision: u64,
    pub fit: String,
}

impl Series<'_> {
    fn check_revision(&self, event: u64, cutoff: u64, revision: u64) -> Result<(), Failure> {
        let end = self
            .rows
            .partition_point(|r| r.event < event || r.event == event && r.available <= cutoff);

        let row = self.rows[..end]
            .last()
            .filter(|r| r.event == event)
            .ok_or(Failure::Missing(event))?;

        if row.revision != revision || row.value.is_none() {
            return Err(Failure::Revision(event));
        }

        Ok(())
    }
}

impl Dataset {
    /// Each active rule names its fit and the time it became available.
    /// Check every incoming edge even when a shared fit was already visited.
    pub fn check_fits<'a>(
        &self,
        fits: &'a BTreeMap<String, Fit>,
        roots: impl IntoIterator<Item = (&'a str, u64)>,
    ) -> Result<BTreeSet<&'a str>, Failure> {
        self.check_lineage(fits, roots, &[])
    }

    pub fn check_lineage<'a>(
        &self,
        fits: &'a BTreeMap<String, Fit>,
        roots: impl IntoIterator<Item = (&'a str, u64)>,
        derived: &'a [FeatureFit],
    ) -> Result<BTreeSet<&'a str>, Failure> {
        let mut pending = roots
            .into_iter()
            .map(|(name, cutoff)| (name, cutoff, false))
            .collect::<Vec<_>>();

        let mut checked = BTreeSet::new();

        if pending.is_empty() && derived.is_empty() {
            return Ok(checked);
        }

        if self.horizon == 0 || self.decisions.windows(2).any(|p| p[0] >= p[1]) {
            return Err(Failure::Schema);
        }

        let visible = |r: &&super::Observation| r.event < self.split && r.available < self.split;

        let features = if derived.is_empty() {
            Series::index(self.features.iter().filter(visible).collect())?
        } else {
            Series::index(self.features.iter().filter(|r| r.available <= r.event).collect())?
        };

        let mut transforms = BTreeMap::new();

        for use_site in derived {
            let t = use_site.decision;

            if self.decisions.binary_search(&t).is_err() || transforms.insert(t, use_site.fit.as_str()).is_some() {
                return Err(Failure::Schema);
            }

            features.check_revision(t, t, use_site.revision)?;
            pending.push((use_site.fit.as_str(), t, false));
        }

        let labels = Series::index(self.labels.iter().filter(visible).collect())?;
        let mut visiting = BTreeSet::new();

        while let Some((name, cutoff, leaving)) = pending.pop() {
            if leaving {
                visiting.remove(name);
                checked.insert(name);
                continue;
            }

            let fit = fits.get(name).ok_or(Failure::Schema)?;

            if fit.frozen > cutoff || fit.frozen >= self.split {
                return Err(Failure::Future(fit.frozen));
            }

            if checked.contains(name) {
                continue;
            }

            if !visiting.insert(name)
                || name.trim().is_empty()
                || fit.method.trim().is_empty()
                || fit.inputs.is_empty() && fit.parents.is_empty()
                || fit.inputs.windows(2).any(|p| p[0].decision >= p[1].decision)
            {
                return Err(Failure::Schema);
            }

            pending.push((name, cutoff, true));

            for row in &fit.inputs {
                let t = row.decision;

                if t > fit.frozen || self.decisions.binary_search(&t).is_err() {
                    return Err(Failure::Future(t));
                }

                features.check_revision(t, t, row.feature_revision)?;

                if let Some(&transform) = transforms.get(&t) {
                    pending.push((transform, t, false));
                }

                if let Some(revision) = row.label_revision {
                    let end = t.checked_add(self.horizon).ok_or(Failure::Range(t))?;

                    if end > fit.frozen {
                        return Err(Failure::Future(end));
                    }

                    labels.check_revision(end, fit.frozen, revision)?;
                }
            }

            pending.extend(fit.parents.iter().map(|parent| (parent.as_str(), fit.frozen, false)));
        }

        Ok(checked)
    }
}

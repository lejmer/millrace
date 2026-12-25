use std::collections::HashSet;
use std::sync::Arc;

use crate::{DiagnosticOutcome, Issue};

/// A query publishes a sorted immutable bag. Union shares the reports.
#[derive(Clone, Debug, Default)]
pub struct DiagnosticBag(Option<Arc<[Arc<Issue>]>>);

impl DiagnosticBag {
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &Issue> {
        self.0.as_deref().unwrap_or(&[]).iter().map(AsRef::as_ref)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_none()
    }

    pub fn has_errors(&self) -> bool {
        self.iter().any(|d| {
            matches!(
                d.kind.outcome(),
                DiagnosticOutcome::CompileTimeError | DiagnosticOutcome::RuntimeError
            )
        })
    }

    pub fn merge<'a>(bags: impl IntoIterator<Item = &'a Self>) -> Self {
        let issues = bags.into_iter().flat_map(|bag| bag.0.as_deref().unwrap_or(&[]).iter().cloned());

        Self::from_shared(issues.collect())
    }

    fn from_shared(mut issues: Vec<Arc<Issue>>) -> Self {
        if issues.is_empty() {
            return Self::default();
        }

        // Preserve producer order for distinct evidence at the same occurrence.
        // Semantic values such as rational pairs need no artificial total ordering.
        let key = |issue: &Arc<Issue>| (issue.span, issue.kind, issue.occurrence);

        issues.sort_by_key(key);

        issues.dedup();

        // Most locations have just one finding. Only ties require checking for
        // non-adjacent duplicates, for example when merging [A, B] with [A].
        if issues.windows(2).any(|pair| key(&pair[0]) == key(&pair[1])) {
            let mut seen = HashSet::new();

            issues.retain(|issue| seen.insert(issue.clone()));
        }

        Self(Some(issues.into()))
    }
}

impl FromIterator<Issue> for DiagnosticBag {
    fn from_iter<I: IntoIterator<Item = Issue>>(issues: I) -> Self {
        Self::from_shared(issues.into_iter().map(Arc::new).collect())
    }
}

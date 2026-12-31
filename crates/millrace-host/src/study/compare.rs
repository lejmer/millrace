//! Compare the evidence exposed to clients without materialising wire pages.
use super::{ResultSet, context, inputs, localized, outputs};
use crate::{Reply, fail, model::Revision};
use millrace::{
    BoundModel, DerivationRule, DerivationStep, OpenReason,
    comparison::Verdict,
    study::{Case, Finding, Trial},
};
use millrace_base::Cancellation;
use millrace_protocol::host::PAGE;
use serde_json::{Value, json};

fn same_trial(x: &BoundModel, a: &Trial, y: &BoundModel, b: &Trial) -> bool {
    // IDs are revision-local. Walk both sorted interfaces by name, skipping
    // unobserved values just as a requested page would.
    inputs(x, a).eq(inputs(y, b)) && outputs(x, a).eq(outputs(y, b))
}

fn same_case(x: &BoundModel, a: &Case, y: &BoundModel, b: &Case) -> bool {
    same_trial(x, &a.baseline, y, &b.baseline)
        && match (&a.treatment, &b.treatment) {
            (Some(t), Some(u)) => same_trial(x, t, y, u),
            (None, None) => true,
            _ => false,
        }
}

fn same_step(x: &DerivationStep, y: &DerivationStep) -> bool {
    // Protocol v1 exposes arithmetic as one class of open reason.
    use DerivationRule::Open;

    use OpenReason::Arithmetic;

    x == y
        || matches!((x.rule, y.rule), (Open(Arithmetic(_)), Open(Arithmetic(_))))
            && x.bound == y.bound
            && x.operand == y.operand
            && x.relation == y.relation
}

fn equal_chunks<T>(a: &[T], b: &[T], token: &dyn Cancellation, equal: impl Fn(&T, &T) -> bool) -> Reply<bool> {
    if a.len() != b.len() {
        return Ok(false);
    }

    for (left, right) in a.chunks(PAGE).zip(b.chunks(PAGE)) {
        if token.cancelled() {
            return Err(fail("cancelled"));
        }

        if !left.iter().zip(right).all(|(x, y)| equal(x, y)) {
            return Ok(false);
        }
    }

    Ok(true)
}

fn evidence(a: &ResultSet, b: &ResultSet, token: &dyn Cancellation) -> Reply<(bool, bool)> {
    use Finding::{Derived, PartialSupports, Supports};

    let same = match (&a.report.finding, &b.report.finding) {
        (Derived(x), Derived(y)) => {
            x.variable == y.variable
                && x.parameter == y.parameter
                && a.outcome == b.outcome
                && a.bound.model().ports.iter().map(|(n, (i, _))| (n, i)).eq(b
                    .bound
                    .model()
                    .ports
                    .iter()
                    .map(|(n, (i, _))| (n, i)))
                && equal_chunks(&x.steps, &y.steps, token, same_step)?
        }
        (Supports(x) | PartialSupports(x, _), Supports(y) | PartialSupports(y, _)) => {
            a.bound
                .study
                .candidates
                .iter()
                .map(|c| &c.name)
                .eq(b.bound.study.candidates.iter().map(|c| &c.name))
                && equal_chunks(x, y, token, PartialEq::eq)?
        }
        (Derived(_) | Supports(_) | PartialSupports(..), _) | (_, Derived(_) | Supports(_) | PartialSupports(..)) => {
            false
        }
        _ => return Ok((false, true)),
    };

    Ok((true, same))
}

pub(crate) fn compare(
    left: &Revision,
    a: &ResultSet,
    right: &Revision,
    b: &ResultSet,
    token: &dyn Cancellation,
    locale: millrace_messages::Locale,
) -> Reply {
    let (x, y) = (&a.report, &b.report);

    let mut changed = x.cases.len().abs_diff(y.cases.len());
    let mut first = None;

    for (i, (l, r)) in x.cases.iter().zip(&y.cases).enumerate() {
        if i % PAGE == 0 && token.cancelled() {
            return Err(fail("cancelled"));
        }

        if !same_case(a.bound.model(), l, b.bound.model(), r) {
            changed += 1;
            first.get_or_insert(i);
        }
    }

    if token.cancelled() {
        return Err(fail("cancelled"));
    }

    let first = if changed == 0 {
        Value::Null
    } else {
        let i = first.unwrap_or_else(|| x.cases.len().min(y.cases.len()));

        json!({"index":i, "left":a.case(i),"right":b.case(i)})
    };

    let (has_evidence, equal_proofs) = evidence(a, b, token)?;

    // Slots are revision-local. Compare the effective domains and
    // intervention values by declared port, even after early refutation.
    let same_design = a.bound.model().ports.iter().all(|(name, (id, _))| {
        let Some((other, _)) = b.bound.model().ports.get(name) else {
            return false;
        };

        a.bound.study.producers.get(id).map(|p| &p.0) == b.bound.study.producers.get(other).map(|p| &p.0)
    }) && a.bound.model().ports.len() == b.bound.model().ports.len();

    let equal_evidence = equal_proofs
        && same_design
        && a.captures == b.captures
        && x.eligible == y.eligible
        && x.domain_complete == y.domain_complete;

    let before = context(left, a);
    let after = context(right, b);

    let verdict = if a.bound.study.form != b.bound.study.form
        || before["signature"] != after["signature"]
        || before["target"] != after["target"]
    {
        Verdict::Incomparable
    } else if a.outcome.inconclusive() || b.outcome.inconclusive() {
        Verdict::Inconclusive
    } else if changed > 0 || before != after || !equal_evidence || a.outcome != b.outcome || x.excluded != y.excluded {
        Verdict::Different
    } else {
        Verdict::Identical
    };

    Ok(json!({
        "verdict":verdict,"changed":changed,"left_cases":x.cases.len(),"right_cases":y.cases.len(),
        "left_excluded":x.excluded,"right_excluded":y.excluded,
        "left_eligible":x.eligible,"right_eligible":y.eligible,
        "left_complete":x.domain_complete,"right_complete":y.domain_complete,
        "left_context":before,"right_context":after,
        "left": a.outcome, "right": b.outcome, "first": first,
        "left_diagnostics": localized(left,a,locale), "right_diagnostics": localized(right,b,locale),
        "has_evidence":has_evidence,"same_evidence":equal_evidence, "same_exclusions": x.excluded==y.excluded
    }))
}

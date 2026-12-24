use super::{ResearchPair, comparison, derivation::write_proof, invalid, reference};
use crate::{
    Observable,
    json::{quantity, scalar, separator},
};
use millrace_assumption_ir::ConstraintRole;
use millrace_expression_evaluator::arithmetic::scalar as ratio;
use millrace_hypotheses::{
    DecisionCase, Observation, PremiseStatus, SubsetOutcome, SupportAnalysis,
};
use std::io::{self, Write};

fn case(out: &mut impl Write, c: DecisionCase) -> io::Result<()> {
    write!(
        out,
        r#"{{"guard":{},"parameter":"{}","variable":"#,
        c.guard, c.parameter
    )?;
    scalar(out, ratio(c.variable))?;
    out.write_all(b"}")
}

pub(super) fn write_observation(
    out: &mut impl Write,
    report: &SupportAnalysis<'_, '_>,
    obs: Observation,
) -> io::Result<()> {
    out.write_all(br#""premises":["#)?;
    for (i, test) in report.tests().iter().enumerate() {
        separator(out, i)?;
        out.write_all(br#"{"reference":"#)?;
        reference(out, test.reference)?;
        let status = match test.status(obs) {
            PremiseStatus::Unknown => "unknown",
            PremiseStatus::Inapplicable => "inapplicable",
            PremiseStatus::Satisfied => "satisfied",
            PremiseStatus::Violated => "violated",
        };
        let role = match test.role {
            ConstraintRole::Candidate => "candidate",
            ConstraintRole::Required => "required",
            ConstraintRole::RequiredStatic => "required_static",
        };
        write!(
            out,
            r#","role":"{role}","status":"{status}","op":"{}""#,
            comparison(test.op)
        )?;
        if let Some((a, b)) = test.evidence(obs) {
            out.write_all(br#","left":"#)?;
            scalar(out, a)?;
            out.write_all(br#","right":"#)?;
            scalar(out, b)?;
        }
        out.write_all(b"}")?;
    }
    out.write_all(b"]")
}

pub(super) fn write_pair(out: &mut impl Write, pair: &ResearchPair<'_, '_, '_>) -> io::Result<()> {
    let cmp = pair.comparison;
    let (Observable::Value(root) | Observable::Positive(root)) = pair.target;
    let positive = matches!(pair.target, Observable::Positive(_));
    write!(
        out,
        r#""target":{{"root":"{}","positive":{positive}}},"intervention":["#,
        root.0
    )?;
    for (i, p) in cmp.premise.iter().enumerate() {
        separator(out, i)?;
        out.write_all(br#"{"premise":"#)?;
        reference(out, p.reference)?;
        out.write_all(b",")?;
        quantity(out, p.ty, p.value)?;
        out.write_all(b"}")?;
    }
    out.write_all(br#"],"first_effect":"#)?;
    if let Some(id) = cmp.first_effect {
        write!(out, r#""{}""#, id.0)?
    } else {
        out.write_all(b"null")?
    }
    write!(out, r#","dependency_path":{},"decisions":["#, !pair.no_path)?;
    for (i, decision) in [&cmp.left, &cmp.right].iter().enumerate() {
        separator(out, i)?;
        let c = pair.cases[i];
        let r = pair
            .analysis
            .region(c)
            .filter(|r| r.admitted)
            .ok_or_else(invalid)?;
        out.write_all(br#"{"case":"#)?;
        case(out, c)?;
        write!(out, r#","prediction":{},"#, r.prediction)?;
        write_observation(out, pair.analysis, c.into())?;
        out.write_all(br#","trace":"#)?;
        decision.write_json(&mut *out)?;
        out.write_all(b"}")?;
    }
    out.write_all(b"],")?;
    write_report(out, pair.analysis)
}

pub(super) fn write_report(
    out: &mut impl Write,
    report: &SupportAnalysis<'_, '_>,
) -> io::Result<()> {
    let domain = report.domain();
    out.write_all(br#""claim":"model_conditional","quantifier":"all_admitted","falsifier":"observed_query_truth_differs_under_same_conditions","domain":{"variable":"#)?;
    write!(
        out,
        r#""{}","guard":"{}","guard_values":[false,true],"max_denominator":"{}","lower":"#,
        domain.variable.0, domain.guard.0, domain.max_denominator
    )?;
    scalar(out, ratio(domain.lower))?;
    out.write_all(br#","upper":"#)?;
    scalar(out, ratio(domain.upper))?;
    out.write_all(br#","parameters":["#)?;
    for (i, p) in domain.parameters.iter().enumerate() {
        separator(out, i)?;
        write!(out, r#""{p}""#)?
    }
    out.write_all(br#"]},"candidates":["#)?;
    for (i, r) in report.candidates().enumerate() {
        separator(out, i)?;
        reference(out, r)?
    }
    out.write_all(br#"],"restrictions":["#)?;
    for (i, test) in report.tests().iter().enumerate() {
        use millrace_hypotheses::PremiseTerm;
        separator(out, i)?;
        out.write_all(br#"{"reference":"#)?;
        reference(out, test.reference)?;
        write!(out, r#","op":"{}""#, comparison(test.op))?;
        for (name, term) in ["guard", "left", "right"].into_iter().zip(test.terms()) {
            write!(out, r#","{name}":"#)?;
            match term {
                PremiseTerm::Variable => out.write_all(br#"{"axis":"variable"}"#)?,
                PremiseTerm::Parameter => out.write_all(br#"{"axis":"parameter"}"#)?,
                PremiseTerm::Guard => out.write_all(br#"{"axis":"guard"}"#)?,
                PremiseTerm::Fixed(v) => {
                    out.write_all(br#"{"constant":"#)?;
                    scalar(out, v)?;
                    out.write_all(b"}")?;
                }
                PremiseTerm::Unsupported => out.write_all(b"null")?,
            }
        }
        out.write_all(b"}")?;
    }
    write!(
        out,
        r#"],"regions":{},"subsets":{},"supports":["#,
        report.regions().len(),
        report.subset_count()
    )?;
    for (i, mask) in report.minimal_supports().enumerate() {
        separator(out, i)?;
        write!(out, r#"{{"mask":"{mask}","witness":"#)?;
        case(out, report.witness(mask, true).ok_or_else(invalid)?)?;
        out.write_all(br#","deletions":["#)?;
        for (j, (bit, c)) in report.deletions(mask).enumerate() {
            separator(out, j)?;
            write!(out, r#"{{"removed":{bit},"counterexample":"#)?;
            case(out, c)?;
            out.write_all(b"}")?;
        }
        out.write_all(b"]}")?;
    }
    out.write_all(br#"],"classification":["#)?;
    for mask in 0..report.subset_count() {
        separator(out, mask)?;
        let outcome = match report.outcome(mask).unwrap() {
            SubsetOutcome::Entailed => "entailed",
            SubsetOutcome::Refuted => "refuted",
            SubsetOutcome::Contingent => "contingent",
            SubsetOutcome::Empty => "empty",
        };
        write!(out, r#""{outcome}""#)?;
    }
    out.write_all(b"],")?;
    write_proof(out, report.proof())
}

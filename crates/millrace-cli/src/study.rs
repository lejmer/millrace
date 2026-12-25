//! Human-readable presentation of public study evidence.
use crate::{driver::Result, run::display};
use millrace::{
    BoundModel, Cell, DerivationRule as Rule, InputId, OperandIr, Relation,
    study::{Finding, Report, Study, Trial},
};
use std::io::Write;
fn port(model: &BoundModel, i: InputId) -> &str {
    model
        .ports
        .iter()
        .find(|(_, v)| v.0 == i)
        .map_or("?", |(k, _)| k)
}
fn bindings(m: &BoundModel, trial: &Trial) -> String {
    m.ports
        .iter()
        .filter_map(|(name, (i, _))| {
            trial
                .inputs
                .get(i)
                .map(|v| format!("{name}={}", display(*v)))
        })
        .collect::<Vec<_>>()
        .join(" ")
}
fn values(m: &BoundModel, trial: &Trial) -> String {
    m.outputs
        .iter()
        .filter_map(|(name, (i, _))| {
            trial
                .outputs
                .get(i)
                .map(|v| format!("{name}={}", display(*v)))
        })
        .collect::<Vec<_>>()
        .join(" ")
}
pub fn print(out: &mut impl Write, m: &BoundModel, s: &Study, r: &Report) -> Result<()> {
    match &r.finding {
        Finding::Empty => writeln!(out, "No eligible cases")?,
        Finding::Open => writeln!(out, "Open obligation")?,
        Finding::Entailed => writeln!(out, "Entailed over {} eligible cases", r.cases.len())?,
        Finding::Refuted => {
            writeln!(out, "Counterexample")?;
            let c = &r.cases[0];
            for (arm, t) in [
                ("baseline", Some(&c.baseline)),
                ("treatment", c.treatment.as_ref()),
            ] {
                if let Some(t) = t {
                    writeln!(out, "{arm}  {}  {}", bindings(m, t), values(m, t))?
                }
            }
        }
        Finding::Records => {
            for (i, c) in r.cases.iter().enumerate() {
                if r.cases.len() > 1 {
                    writeln!(out, "Case {i}  {}", bindings(m, &c.baseline))?
                }
                for (name, read, site) in &s.records {
                    let a = c.baseline.read(*read, *site)?;
                    if let Some(t) = &c.treatment {
                        let b = t.read(*read, *site)?;
                        let delta = match (a, b) {
                            (Cell::Int(x), Cell::Int(y)) => {
                                Some((i128::from(y) - i128::from(x)).to_string())
                            }
                            (Cell::Ratio(x), Cell::Ratio(y)) => {
                                y.checked_sub(x).ok().map(|q| display(Cell::Ratio(q)))
                            }
                            _ => None,
                        };
                        write!(out, "{name}  {} -> {}", display(a), display(b))?;
                        if let Some(d) = delta {
                            write!(out, "  delta = {d}")?
                        }
                        writeln!(out)?
                    } else {
                        writeln!(out, "{name} = {}", display(a))?
                    }
                }
            }
        }
        Finding::Supports(proofs) => {
            writeln!(
                out,
                "On successful evaluation, {} minimal supports",
                proofs.len()
            )?;
            for proof in proofs {
                let names = s
                    .candidates
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| proof.mask & (1 << i) != 0)
                    .map(|(_, c)| c.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                writeln!(out, "{{{names}}}")?;
                if s.explain {
                    for (i, j) in &proof.removals {
                        writeln!(
                            out,
                            "  remove {}  {}",
                            s.candidates[*i].name,
                            bindings(m, &r.cases[*j].baseline)
                        )?
                    }
                }
            }
        }
        Finding::Derived(d) => {
            writeln!(
                out,
                "Conditional on successful evaluation and active contracts"
            )?;
            if !d.complete() {
                writeln!(out, "Open obligation after {} steps", d.steps.len())?;
                return Ok(());
            }
            let mut pending = vec![(0, String::new())];
            while let Some((i, prefix)) = pending.pop() {
                let step = d.steps[i];
                match step.rule {
                    Rule::Equivalent(j) => pending.push((j, prefix)),
                    Rule::Select {
                        guard: OperandIr::Input(g),
                        when_true,
                        when_false,
                    } => {
                        pending.push((when_false, format!("{prefix}if !{} then ", port(m, g))));
                        pending.push((when_true, format!("{prefix}if {} then ", port(m, g))));
                    }
                    Rule::Known(v) => writeln!(out, "{prefix}{v}")?,
                    Rule::Input => {
                        let OperandIr::Input(id) = step.operand else {
                            unreachable!()
                        };
                        let cmp = match step.relation {
                            Relation::AtLeast => ">=",
                            Relation::AtMost => "<=",
                            Relation::Less => "<",
                            Relation::Greater => ">",
                        };
                        write!(out, "{prefix}{} {cmp} ", port(m, id))?;
                        let b = step.bound;
                        if let Some(p) = d.parameter.filter(|_| b.coefficient.numerator() != 0) {
                            if b.offset.numerator() != 0 {
                                write!(out, "{} + ", display(Cell::Ratio(b.offset)))?
                            }
                            if b.coefficient.numerator() == 1 {
                                writeln!(out, "{} / {}", port(m, p), b.coefficient.denominator())?
                            } else {
                                writeln!(
                                    out,
                                    "{} * {}",
                                    port(m, p),
                                    display(Cell::Ratio(b.coefficient))
                                )?
                            }
                        } else {
                            writeln!(out, "{}", display(Cell::Ratio(b.offset)))?
                        }
                    }
                    Rule::Both(a, b) | Rule::Either(a, b) => {
                        let op = if matches!(step.rule, Rule::Either(..)) {
                            "or"
                        } else {
                            "and"
                        };
                        pending.push((b, format!("{prefix}{op} ")));
                        pending.push((a, prefix));
                    }
                    _ => writeln!(out, "{prefix}unresolved guard")?,
                }
            }
        }
    }
    if r.excluded != 0 {
        writeln!(out, "Excluded cases = {}", r.excluded)?
    }
    Ok(())
}

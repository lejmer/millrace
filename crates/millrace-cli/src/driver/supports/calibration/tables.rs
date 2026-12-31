use super::{Evaluation, Result, Simulation, Valuation, bound, dataset, failure};
use millrace::calibration::{Residual, Side};
use millrace_export::Dataset;
use millrace_results::{Cell::*, table};
use serde_json::Value;

pub(super) fn save(
    options: &dataset::Options,
    v: &Valuation,
    pairs: &[Simulation],
    status: &str,
    metadata: Value,
) -> Result<()> {
    let mut schemas = vec![
        table!("starts","Calibration attempts in declaration order",[family,attempt],[],family:Utf8,attempt:U64,selected:Bool,evaluations:U64,failure:Utf8 true,training_loss:F64 true,gradient:F64 true,condition:F64 true),
        table!("parameters","Start and fitted values with active constraints",[family,attempt,ordinal],["starts"],family:Utf8,attempt:U64,ordinal:U64,initial:F64,value:F64 true,active:Utf8 true),
        table!("residuals","Selected fit against synchronized quotes in storage units",[family,sequence],["starts"],family:Utf8,sequence:U64,revision:U64,published:U64,role:Utf8,call:Bool,strike:F64,years:F64,bid:F64,ask:F64,price:F64,error:F64,scaled:F64,inside:Bool,zero_rate:F64,local_scale:F64 true),
        table!("paired","Common draws against the selected control in storage units",[family,sequence],["residuals"],family:Utf8,sequence:U64,analytic_control:F64,analytic_alternative:F64,control:F64,control_error:F64,alternative:F64,alternative_error:F64,difference:F64,standard_error:F64,control_residual:F64 true,alternative_residual:F64,paired_residual:F64,law_identity:Utf8),
    ];

    if v.curve.is_some() {
        schemas.push(table!("forwards","Observed continuous forward strip",[sequence],[],sequence:U64,revision:U64,published:U64,start_tick:U64,end_tick:U64,basis_points:I64));
    }

    let Some(mut output) = options.open(schemas, vec![])? else {
        return Ok(());
    };

    let data = &mut output.data;
    let c = &v.comparison;

    for fit in &c.models {
        family(data, &fit.model.name, fit)?;
    }

    for pair in pairs {
        let r = &pair.report;

        data.push(
            3,
            &[
                Text(&pair.family),
                U64(pair.sequence),
                F64(r.analytic[0]),
                F64(r.analytic[1]),
                F64(r.baseline.mean),
                F64(r.baseline.standard_error),
                F64(r.alternative.mean),
                F64(r.alternative.standard_error),
                F64(r.difference.mean),
                F64(r.difference.standard_error),
                if r.sampled_control {
                    F64(r.discrepancies[0])
                } else {
                    Null
                },
                F64(r.discrepancies[1]),
                F64(r.discrepancies[2]),
                Text("unverified"),
            ],
        )?;
    }

    if let Some(curve) = &v.curve {
        for node in curve.segments() {
            data.push(
                4,
                &[
                    U64(node.fact.key.sequence),
                    U64(node.fact.revision.into()),
                    U64(node.available.tick),
                    U64(node.start),
                    U64(node.end),
                    I64(node.basis_points),
                ],
            )?;
        }
    }

    options.finish(output, "study", status, metadata)
}

fn family(data: &mut Dataset, name: &str, model: &Evaluation) -> Result<()> {
    let selected = model.selected;

    for (i, trial) in model.trials.iter().enumerate() {
        let id = U64(i as u64);

        let (evaluations, error, loss, gradient, condition) = match &trial.outcome {
            Ok(fit) => (
                fit.evaluations,
                Null,
                F64(fit.sum_squares),
                F64(fit.projected_gradient),
                F64(fit.condition),
            ),
            Err(e) => (e.evaluations, Text(failure(e.failure)), Null, Null, Null),
        };

        data.push(
            0,
            &[
                Text(name),
                id,
                Bool(selected == Some(i)),
                U64(evaluations as u64),
                error,
                loss,
                gradient,
                condition,
            ],
        )?;

        for (j, &initial) in trial.initial.iter().enumerate() {
            let (value, active) = match &trial.outcome {
                Ok(fit) => (F64(fit.parameters[j]), Text(bound(fit.active[j]))),
                Err(_) => (Null, Null),
            };

            data.push(1, &[Text(name), id, U64(j as u64), F64(initial), value, active])?;
        }
    }

    if model.best().is_some() && data.selected(2) {
        residuals(data, name, "training", &model.training)?;
        residuals(data, name, "validation", &model.validation)?;
    }

    Ok(())
}

fn residuals(data: &mut Dataset, name: &str, role: &str, rows: &[Residual]) -> Result<()> {
    for row in rows {
        let q = &row.quote;

        data.push(
            2,
            &[
                Text(name),
                U64(q.fact.key.sequence),
                U64(q.fact.revision.into()),
                U64(q.fact.available.tick),
                Text(role),
                Bool(q.contract.side == Side::Call),
                F64(q.contract.strike),
                F64(q.contract.years),
                F64(q.bid),
                F64(q.ask),
                F64(row.price),
                F64(row.error),
                F64(row.scaled),
                Bool(row.inside),
                F64(q.rate),
                row.local_scale.map_or(Null, F64),
            ],
        )?;
    }

    Ok(())
}

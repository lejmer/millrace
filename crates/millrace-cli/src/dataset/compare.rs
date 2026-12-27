//! Host v1 supplies the first divergent case, not a second study execution.
use super::{Options, Result};
use millrace_results::{Cell::*, table};
use serde_json::{Value, json};

pub fn save(options: &Options, result: &Value, hashes: &[String]) -> Result<()> {
    let Some(mut p) = options.open(
        vec![
            table!("comparison", "Host evidence comparison", [study], [], study: Utf8, left_finding: Utf8,
            right_finding: Utf8, same_evidence: Bool, same_exclusions: Bool, first_case: U64 true),
            table!("differences", "Paired values at the first differing case", [case_id, side, arm, role, name],
            ["comparison"], case_id: U64, side: Utf8, arm: Utf8, role: Utf8, name: Utf8, integer: I64 true,
            denominator: I64 true, boolean: Bool true),
        ],
        vec![],
    )?
    else {
        return Ok(());
    };

    let c = &result["comparison"];
    let missing = || std::io::Error::from(std::io::ErrorKind::InvalidData);
    let first = c["first"]["index"].as_u64();

    p.data.push(
        0,
        &[
            Text(result["name"].as_str().ok_or_else(missing)?),
            Text(c["left"].as_str().ok_or_else(missing)?),
            Text(c["right"].as_str().ok_or_else(missing)?),
            Bool(c["same_evidence"].as_bool().ok_or_else(missing)?),
            Bool(c["same_exclusions"].as_bool().ok_or_else(missing)?),
            first.map_or(Null, U64),
        ],
    )?;

    if let Some(i) = first {
        for side in ["left", "right"] {
            for arm in ["baseline", "treatment"] {
                for role in ["inputs", "outputs"] {
                    if let Some(fields) = c["first"][side][arm][role].as_object() {
                        for (name, value) in fields {
                            let values = if let Some(n) = value["int"].as_i64() {
                                [I64(n), Null, Null]
                            } else if let Some(b) = value["bool"].as_bool() {
                                [Null, Null, Bool(b)]
                            } else {
                                [
                                    I64(value["ratio"][0].as_i64().ok_or_else(missing)?),
                                    I64(value["ratio"][1].as_i64().ok_or_else(missing)?),
                                    Null,
                                ]
                            };

                            p.data.push(
                                1,
                                &[
                                    U64(i),
                                    Text(side),
                                    Text(arm),
                                    Text(role),
                                    Text(name),
                                    values[0],
                                    values[1],
                                    values[2],
                                ],
                            )?;
                        }
                    }
                }
            }
        }
    }

    options.finish(
        p,
        "compare",
        "completed",
        json!({
            "host_version":result["v"],"verdict":c["verdict"],"changed":c["changed"],
            "left_context":c["left_context"],"right_context":c["right_context"],
            "steps":result["steps"],
            "revisions":result["revisions"],
            "left":result["left"],
            "right":result["right"],
            "source_sha256":hashes,
            "left_diagnostics":c["left_diagnostics"],
            "right_diagnostics":c["right_diagnostics"]
        }),
    )
}

/// Store estimates in the same units as the underlying scalar series.
pub fn paired(
    options: &Options,
    r: &millrace_frontend::comparison::Comparison,
    audit: Option<&millrace_frontend::comparison::substitution::Audit>,
    metadata: Value,
) -> Result<()> {
    use millrace::comparison::Aggregation;

    let Some(mut p)=options.open(vec![
        table!("effects","Paired estimates in storage units",[metric],[],metric:Utf8,unit:Utf8 true,scale:U64,aggregation:Utf8,pairs:U64,unchanged:U64,baseline:F64 true,alternative:F64 true,difference:F64 true,standard_error:F64 true),
        table!("interventions","Applied policy edits",[path],[],path:Utf8,baseline:Utf8,alternative:Utf8),
        table!("decisions","First paired decision differences",[ordinal,arm],[],ordinal:U64,arm:Utf8,replicate:U64,tick:U64,batch:U64,route:Utf8,occurrence:U64,delivery:U64 true,parent_route:Utf8 true,parent_tick:U64 true,action_json:Utf8 true),
        table!("accuracy","Matched replacement errors in storage units with display-unit bounds",[metric,contrast],["effects"],metric:Utf8,contrast:Utf8,pairs:U64,reference:F64 true,replacement:F64 true,error:F64 true,standard_error:F64 true,limit:F64 true,percent:Bool,metric_verdict:Utf8),
        table!("costs","Observed cost over both policies",[model],[],model:Utf8,transitions:U64,peak_pending:U64,elapsed_ns:U64)
    ],vec![])?else{return Ok(());};

    for m in &r.metrics {
        let e = m.effect;

        let mode = match m.aggregation {
            Aggregation::Sum => "sum",
            Aggregation::Close => "close",
        };

        p.data.push(
            0,
            &[
                Text(&m.name),
                m.unit.as_deref().map_or(Null, Text),
                U64(m.scale.into()),
                Text(mode),
                U64(e.map_or(0, |x| x.pairs)),
                U64(e.map_or(0, |x| x.unchanged)),
                e.map_or(Null, |x| F64(x.baseline)),
                e.map_or(Null, |x| F64(x.alternative)),
                e.map_or(Null, |x| F64(x.difference)),
                e.and_then(|x| x.standard_error).map_or(Null, F64),
            ],
        )?;
    }

    for c in &r.changes {
        p.data.push(
            1,
            &[
                Text(&c.path),
                Text(&c.baseline.to_string()),
                Text(&c.alternative.to_string()),
            ],
        )?;
    }

    if let Some(log) = &r.explanation {
        for (i, row) in log.differences.iter().enumerate() {
            for (arm, fact) in [
                (&r.baseline, &row.baseline),
                (&r.alternative, &row.alternative),
            ] {
                let parent = fact.as_ref().and_then(|f| f.parent.as_ref());
                let action = fact.as_ref().map(|f| json!(&f.action).to_string());

                p.data.push(
                    2,
                    &[
                        U64(i as u64),
                        Text(arm),
                        U64(log.replicate),
                        U64(row.at.tick),
                        U64(row.at.batch.into()),
                        Text(&row.route),
                        U64(row.ordinal as u64),
                        fact.as_ref().map_or(Null, |f| U64(f.delivery)),
                        parent.map_or(Null, |p| Text(&p.route)),
                        parent.map_or(Null, |p| U64(p.at.tick)),
                        action.as_deref().map_or(Null, Text),
                    ],
                )?;
            }
        }
    }

    if let Some(a) = audit {
        use millrace::comparison::accuracy::Limit;

        for check in &a.checks {
            for (name, e, bound) in [
                ("baseline", check.baseline, check.tolerance.map(|v| v.baseline)),
                ("response", check.response, check.tolerance.map(|v| Limit::Absolute(v.response))),
            ] {
                let limit = bound.map_or(Null, |x| match x {
                    Limit::Absolute(v) | Limit::Percent(v) => F64(v),
                });

                let verdict = json!(check.verdict);

                p.data.push(
                    3,
                    &[
                        Text(&check.name),
                        Text(name),
                        U64(e.map_or(0, |x| x.pairs)),
                        e.map_or(Null, |x| F64(x.baseline)),
                        e.map_or(Null, |x| F64(x.alternative)),
                        e.map_or(Null, |x| F64(x.difference)),
                        e.and_then(|x| x.standard_error).map_or(Null, F64),
                        limit,
                        Bool(matches!(bound, Some(Limit::Percent(_)))),
                        Text(verdict.as_str().unwrap()),
                    ],
                )?;
            }
        }

        let count = |n: u128| u64::try_from(n).map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidData));

        for (model, cost) in [
            ("reference", &a.reference_cost),
            ("replacement", &a.replacement_cost),
        ] {
            p.data.push(
                4,
                &[
                    Text(model),
                    U64(count(cost.transitions)?),
                    U64(cost.peak_pending as u64),
                    U64(count(cost.elapsed_ns)?),
                ],
            )?;
        }
    }

    options.finish(p, "compare", "completed", metadata)
}

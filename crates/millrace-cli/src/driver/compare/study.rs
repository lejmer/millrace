use super::{Report, clean};
use crate::presentation::quantity::decimal;
use millrace_messages::Label as L;
use serde_json::Value;
use std::{
    collections::BTreeSet,
    io::{self, Write},
};

fn parts(v: &Value) -> Option<(i128, i128)> {
    if let Some(n) = v["int"].as_i64() {
        return Some((n.into(), 1));
    }

    Some((v["ratio"][0].as_i64()?.into(), v["ratio"][1].as_i64()?.into()))
}

fn keys<'a>(a: &'a Value, b: &'a Value) -> BTreeSet<&'a String> {
    [a, b].into_iter().filter_map(Value::as_object).flat_map(|m| m.keys()).collect()
}

fn values(out: &mut impl Write, ui: &Report, c: &Value, arm: &str, role: &str, label: L) -> io::Result<()> {
    let side = |s: &str| &c["first"][s][arm][role];

    let (a, b) = (side("left"), side("right"));

    let mut rows = Vec::new();

    for key in keys(a, b) {
        let (x, y) = (&a[key], &b[key]);

        if x == y && ui.options.feedback.verbose == 0 {
            continue;
        }

        let ty = &c["left_context"]["signature"][role][key];
        let scale = ty["scale"].as_i64().unwrap_or_default();
        let mut name = clean(key);

        if let Some(basis) = ty["basis"].as_array().filter(|v| !v.is_empty()) {
            let units = basis
                .iter()
                .map(|f| {
                    let unit = f["unit"].as_str().unwrap_or_default();

                    if f["power"] == 1 {
                        unit.to_owned()
                    } else {
                        format!("{unit}^{}", f["power"])
                    }
                })
                .collect::<Vec<_>>()
                .join(" ");

            if ty["scale"].as_i64().is_none() {
                name.push_str(&format!(" · {}", ui.label(L::Storage)));
            }

            name.push_str(&format!(" ({units})"));
        }

        let show = |v: &Value| {
            if let Some((n, d)) = parts(v) {
                decimal(n, d, scale)
            } else {
                v.as_bool().map_or_else(|| "—".into(), |x| x.to_string())
            }
        };

        let delta = match (parts(x), parts(y)) {
            (Some((a, b)), Some((c, d))) => {
                let n = c * b - a * d;

                let prefix = if n > 0 {
                    "+"
                } else {
                    ""
                };

                format!("{prefix}{}", decimal(n, b * d, scale))
            }
            _ => "—".into(),
        };

        rows.push(vec![name, show(x), show(y), delta]);
    }

    if !rows.is_empty() {
        ui.section(out, label)?;
        ui.table(out, &[L::Name, L::Original, L::Revised, L::Change], &rows)?;
    }

    Ok(())
}

pub(super) fn write(out: &mut impl Write, ui: &Report, r: &Value) -> io::Result<()> {
    let c = &r["comparison"];

    let verdict = match c["verdict"].as_str() {
        Some("identical") => L::Identical,
        Some("different") => L::Different,
        Some("incomparable") => L::Incomparable,
        _ => L::Inconclusive,
    };

    ui.title(out, L::Comparison, r["name"].as_str().unwrap(), verdict)?;
    writeln!(out)?;

    let finding = |k: &str| {
        ui.label(match c[k].as_str() {
            Some("empty") => L::Empty,
            Some("entailed") => L::Entailed,
            Some("refuted") => L::Refuted,
            Some("open") => L::Open,
            Some("derived") => L::Derive,
            Some("supports") => L::Supports,
            Some("partial") => L::Partial,
            _ => L::StudyRecords,
        })
    };

    let pair = |k: &str| format!("{} → {}", c[format!("left_{k}")], c[format!("right_{k}")]);

    ui.fields(
        out,
        &[
            (L::Original, clean(r["left"].as_str().unwrap())),
            (L::Revised, clean(r["right"].as_str().unwrap())),
            (L::Finding, format!("{} → {}", finding("left"), finding("right"))),
            (L::Cases, pair("cases")),
            (L::Changed, c["changed"].to_string()),
            (L::Excluded, pair("excluded")),
            (
                L::ProofEvidence,
                ui.label(if c["has_evidence"] == false {
                    L::NoProof
                } else if c["same_evidence"] == true {
                    L::Same
                } else {
                    L::Different
                }),
            ),
        ],
    )?;

    let mut context = Vec::new();

    let (x, y) = (&c["left_context"], &c["right_context"]);

    for key in keys(&x["premises"], &y["premises"]) {
        let describe = |v: &Value| v["premises"][key]["source"].as_str().map_or_else(|| "—".into(), clean);

        if x["premises"][key] != y["premises"][key] || ui.options.feedback.verbose > 0 {
            context.push(vec![key.clone(), describe(x), describe(y)]);
        }
    }

    for (key, label) in [("conditions", L::Conditions), ("target", L::Target)] {
        if x[key] != y[key] || ui.options.feedback.verbose > 0 {
            let show = |v: &Value| match &v[key] {
                Value::Array(values) => values
                    .iter()
                    .filter_map(Value::as_str)
                    .map(clean)
                    .collect::<Vec<_>>()
                    .join(", "),
                val => val.as_str().map_or_else(|| "—".into(), clean),
            };

            context.push(vec![ui.label(label), show(x), show(y)]);
        }
    }

    if !context.is_empty() {
        ui.section(
            out,
            if ui.options.feedback.verbose == 0 {
                L::AssumptionChanges
            } else {
                L::Assumptions
            },
        )?;

        ui.table(out, &[L::Name, L::Original, L::Revised], &context)?;
    }

    if let Some(index) = c["first"]["index"].as_u64().filter(|_| c["verdict"] != "incomparable") {
        ui.section(out, L::FirstChange)?;
        ui.fields(out, &[(L::Case, (index + 1).to_string())])?;
        ui.layout.hint(out, 4, ui.label(L::ByPosition))?;

        for (arm, input, output) in [
            ("baseline", L::BaselineInputs, L::BaselineOutputs),
            ("treatment", L::TreatmentInputs, L::TreatmentOutputs),
        ] {
            values(out, ui, c, arm, "inputs", input)?;
            values(out, ui, c, arm, "outputs", output)?;
        }
    }

    for (severity, label) in [("warning", L::Warnings), ("open", L::Notes)] {
        let warnings: BTreeSet<_> = ["left_diagnostics", "right_diagnostics"]
            .iter()
            .filter_map(|k| c[*k].as_array())
            .flatten()
            .filter(|d| d["level"] == severity)
            .map(|d| {
                format!(
                    "{}  {}",
                    d["code"].as_str().unwrap_or(""),
                    clean(d["message"].as_str().unwrap_or(""))
                )
            })
            .collect();

        if !warnings.is_empty() {
            ui.section(out, label)?;

            for w in warnings {
                writeln!(out, "    {w}")?;
            }
        }
    }

    Ok(())
}

use super::Result;
use crate::presentation::findings::{Report, clean};
use millrace_host::empirical::inspection::{Plan, Row};
use millrace_messages::Label as L;
use millrace_results::{Cell::*, table};
use serde_json::{Value, json};
use std::io::{self, Write};
use unicode_width::UnicodeWidthStr;

fn unit_name(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name)
}

fn description(ty: &Value) -> String {
    if let Some(name) = ty["name"].as_str() {
        let mut result = unit_name(name).to_string();

        if let Some(args) = ty["arguments"].as_array()
            && !args.is_empty()
        {
            result.push_str(&format!("<{}>", args.iter().map(description).collect::<Vec<_>>().join(", ")));
        }

        return result;
    }

    if let Some(inner) = ty.get("inner") {
        return format!("{}?", description(inner));
    }

    let mut result = ty["domain"].as_str().unwrap_or_default().to_owned();

    if let Some(basis) = ty["basis"].as_array()
        && !basis.is_empty()
    {
        let factors = basis
            .iter()
            .map(|b| {
                let unit = unit_name(b["unit"].as_str().unwrap_or_default());
                let power = &b["power"];

                if power == 1 {
                    unit.to_owned()
                } else if power.is_object() {
                    format!("{unit}^({}/{})", power["numerator"], power["denominator"])
                } else {
                    format!("{unit}^{power}")
                }
            })
            .collect::<Vec<_>>();

        result.push_str(&format!("[{}]", factors.join(" ")));
    }

    result
}

fn summary(row: &Row) -> String {
    let v = &row.details;
    let field = |key: &str| v[key].as_str().unwrap_or_default();

    match row.role {
        "dataset" => format!("{} · {} · {} Hz", field("provider"), field("schema"), v["ticks_per_second"]),
        "training" | "holdout" | "validation" => {
            format!("{} · [{}, {})", field("sample"), v["start"], v["end_exclusive"])
        }
        "lookup" => format!(
            "{} · known_at({})",
            v["column"].as_str().or_else(|| v["partition"].as_str()).unwrap_or("…"),
            v["known_at"]
        ),
        _ => format!("{} · {}", clean(field("physical")), description(&v["type"])),
    }
}

fn declaration_name(row: &Row) -> String {
    match row.role {
        "dataset" => row.source.to_owned(),
        "lookup" => format!("{} → {}", row.source, row.name),
        _ => {
            let scope = row.details["sample"].as_str().unwrap_or(row.source);

            format!("{scope}.{}", row.name)
        }
    }
}

fn declaration_sites(ui: &Report, out: &mut impl Write, rows: &[Row]) -> io::Result<()> {
    ui.section(out, L::DeclarationSites)?;

    let labels = ui.layout.names(rows.iter().map(declaration_name), 4);

    for (i, row) in rows.iter().enumerate() {
        let start = &row.site["range"]["start"];

        let location = match (row.site["uri"].as_str(), start["line"].as_u64(), start["character"].as_u64()) {
            (Some(path), Some(line), Some(column)) => {
                let path = clean(path);

                #[cfg(windows)]
                let path = path.replace('\\', "/");

                format!("{path}:{}:{}", line + 1, column + 1)
            }
            _ => "-".to_owned(),
        };

        write!(out, "    ")?;
        labels.field(out, ui.layout, 4, i, location.width(), ui.layout.paint.value(&location))?;
    }

    Ok(())
}

pub(super) fn render(ui: &Report, plan: Plan, out: &mut impl Write) -> Result<()> {
    let options = &ui.options.dataset;

    let schema = table!("observation_plan","Declared observations without accessing providers",[ordinal],[],
        ordinal:U64,source:Utf8,name:Utf8,role:Utf8,details:Utf8,site:Utf8);

    if let Some(mut output) = options.open(vec![schema], vec![])? {
        for (i, row) in plan.rows.iter().enumerate() {
            output.data.push(
                0,
                &[
                    U64(i as u64),
                    Text(row.source),
                    Text(row.name),
                    Text(row.role),
                    Text(&row.details.to_string()),
                    Text(&row.site.to_string()),
                ],
            )?;
        }

        options.finish(output, "inspect", "checked", json!({"study":plan.name,"model":plan.model}))?;
    }

    ui.render(out, &plan, |mut out| {
        ui.title(&mut out, L::Inspection, plan.name, L::Checked)?;
        writeln!(out)?;
        ui.fields(&mut out, &[(L::Model, plan.model.clone())])?;

        if !plan.rows.is_empty() {
            ui.section(&mut out, L::ObservationPlan)?;

            let rows = plan
                .rows
                .iter()
                .map(|r| {
                    vec![
                        r.source.to_string(),
                        r.role.to_string(),
                        r.name.to_string(),
                        summary(r),
                    ]
                })
                .collect::<Vec<_>>();

            ui.table(&mut out, &[L::Source, L::PlanRole, L::Name, L::Details], &rows)?;

            let mut hint = ui.label(L::PlanOnly);

            if ui.options.feedback.verbose > 0 {
                declaration_sites(ui, &mut out, &plan.rows)?;
            } else if !ui.options.feedback.quiet {
                hint.push_str(" · ");
                hint.push_str(&ui.label(L::DeclarationHint));
            }

            ui.layout.hint(&mut out, 4, hint)?;
        }

        Ok(())
    })?;

    Ok(())
}

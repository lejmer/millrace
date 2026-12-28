//! Source-only planning. A client gets logical roles and declared mappings,
//! never a provider path, inventory or a hidden row count.
use millrace_base::Cancellation;
use millrace_diagnostics::{Issue, IssueKind};
use millrace_model_ir::{
    data::{Column, Provider, Role, Source},
    study::{Producer, Study},
};
use millrace_protocol::schema::ty;
use millrace_source::SourceSpan;
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Serialize)]
pub struct Plan<'a> {
    pub name: &'a str,
    pub model: String,
    pub offset: usize,
    pub total: usize,
    pub rows: Vec<Row<'a>>,
}

#[derive(Serialize)]
pub struct Row<'a> {
    pub source: &'a str,
    pub name: &'a str,
    pub role: &'static str,
    pub site: Value,
    pub details: Value,
}

fn column<'a>(w: &millrace_frontend::Workspace, source: &'a Source, c: &'a Column) -> Row<'a> {
    let role = match c.role {
        Role::Sequence => "sequence",
        Role::Event => "event",
        Role::Revision => "revision",
        Role::Available => "available",
        Role::Value(_) => "value",
    };

    Row {
        source: &source.name,
        name: &c.name,
        role,
        site: crate::model::location(w, c.site),
        details: json!({"physical":c.physical,"type":ty(&c.ty),"encoded":c.encoding.is_some()}),
    }
}

/// All sources that the checked study can demand, including partitions
/// intended for a separate estimation or calibration workflow.
pub fn sources(study: &Study) -> BTreeMap<SourceSpan, &Source> {
    let mut sources = BTreeMap::new();

    for partitions in study.samples.values() {
        for p in partitions.values() {
            sources.insert(p.source.site, p.source.as_ref());
        }
    }

    for (producer, _) in study.producers.values() {
        if let Producer::Observation { query, .. } = producer {
            sources.insert(query.source.site, query.source.as_ref());
        }
    }

    sources
}

pub fn inspect<'a>(
    w: &millrace_frontend::Workspace,
    name: &'a str,
    study: &'a Study,
    offset: usize,
    limit: usize,
    stop: &dyn Cancellation,
) -> Result<Plan<'a>, Issue> {
    let mut rows = Vec::new();
    let mut total = 0;

    let mut add = |make: &dyn Fn() -> Row<'a>| {
        if stop.cancelled() {
            return Err(Issue::new(study.site, IssueKind::ResourceLimit));
        }

        if total >= offset && rows.len() < limit {
            rows.push(make());
        }

        total += 1;

        Ok(())
    };

    for source in sources(study).into_values() {
        add(&|| Row {
            source: &source.name,
            name: &source.name,
            role: "dataset",
            site: crate::model::location(w, source.site),
            details: json!({
                "provider":match source.provider{Provider::Csv=>"csv",Provider::Parquet=>"parquet"},
                "schema":source.schema.qualified(),
                "row":ty(&source.row),
                "ticks_per_second":source.frequency.hz(),
                "projected_columns":source.columns.len(),
                "delivery":"publication",
            }),
        })?;

        for c in &source.columns {
            add(&|| column(w, source, c))?;
        }
    }

    for partitions in study.samples.values() {
        for p in partitions.values() {
            add(&|| Row {
                source: &p.source.name,
                name: &p.name,
                role: p.purpose.name(),
                site: crate::model::location(w, p.site),
                details: json!({"sample":p.sample,"start":p.start,"end_exclusive":p.end}),
            })?;
        }
    }

    for (port, (producer, site)) in &study.producers {
        let Producer::Observation { query, .. } = producer else {
            continue;
        };

        let source = &query.source;

        add(&|| Row {
            source: &source.name,
            name: &study.instance,
            role: "lookup",
            site: crate::model::location(w, *site),
            details: json!({
                "port":port.0,
                "known_at":query.decision,
                "event":query.event,
                "partition":query.partition.as_ref().map(|p|format!("{}.{}",p.sample,p.name)),
                "column":query.column.and_then(|id|source.columns.iter().find(|c|c.role==Role::Value(id))).map(|c|&c.name),
                "selector":query.column.is_none()
            }),
        })?;
    }

    Ok(Plan {
        name,
        model: study.model.qualified().to_string(),
        offset,
        total,
        rows,
    })
}

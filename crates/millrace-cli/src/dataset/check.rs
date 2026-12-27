use super::{Options, Result, Workspace, digest};
use millrace_diagnostics::{DiagnosticOutcome, Issue};
use millrace_results::{Cell::*, table};
use serde_json::json;

pub fn save<'a>(
    options: &Options,
    command: &str,
    w: &Workspace,
    issues: impl Iterator<Item = &'a Issue>,
    status: &str,
) -> Result<()> {
    let schemas = vec![
        table!("files", "Checked source snapshots", [file_id], [], file_id: U64, path: Utf8, bytes: U64, sha256:
            Utf8),
        table!("diagnostics", "Compiler diagnostics with half-open byte ranges", [diagnostic_id], ["files"],
            diagnostic_id: U64, code: Utf8, severity: Utf8, file_id: U64, start: U64, end: U64),
        table!("related", "Additional source locations", [diagnostic_id, ordinal], ["diagnostics"],
            diagnostic_id: U64, ordinal: U64, file_id: U64, start: U64, end: U64),
    ];

    let Some(mut p) = options.open(schemas, vec![])? else {
        return Ok(());
    };

    for (id, file) in w.files() {
        let bytes = file.text().as_bytes();

        p.data.push(
            0,
            &[
                U64(id.into()),
                Text(file.origin()),
                U64(bytes.len() as u64),
                Text(&digest(bytes)),
            ],
        )?;
    }

    for (i, d) in issues.enumerate() {
        let severity = match d.kind.outcome() {
            DiagnosticOutcome::Warning => "warning",
            DiagnosticOutcome::OpenObligation => "note",
            _ => "error",
        };

        let id = U64(i as u64);
        let s = d.span;

        p.data.push(
            1,
            &[
                id,
                Text(d.kind.code()),
                Text(severity),
                U64(s.source().file.into()),
                U64(s.range().start as u64),
                U64(s.range().end as u64),
            ],
        )?;

        for (j, s) in d.related.iter().enumerate() {
            p.data.push(
                2,
                &[
                    id,
                    U64(j as u64),
                    U64(s.source().file.into()),
                    U64(s.range().start as u64),
                    U64(s.range().end as u64),
                ],
            )?;
        }
    }

    options.finish(p, command, status, json!({}))
}

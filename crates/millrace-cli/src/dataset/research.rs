use super::{Options, Result, Workspace, digest, sources};
use millrace::inference::{Content, Rule};
use millrace_export::Dataset;
use millrace_frontend::research::{Report, Status};
use millrace_results::{Cell::*, Schema, table};
use serde_json::json;

fn rules() -> [Schema; 2] {
    [
        table!("assumptions", "Effective rules and source expressions", [rule_id, revision], [], rule_id: Utf8,
            revision: U64, target: Utf8, category: Utf8, statement: Utf8, unit: Utf8, rationale: Utf8, origin:
            Utf8, start: U64, end: U64, available: U64, entity: U64 true, information: U64 true, private_to:
            U64 true, priority: U64, kind: Utf8, integer: I64 true, boolean: Bool true, file_id: U64 true,
            byte_start: U64 true, byte_end: U64 true, calibration: Utf8 true, expires: U64 true, withdrawn: U64 true),
        table!("references", "Ordered rule references and alternatives", [rule_id, revision, kind, ordinal],
            ["assumptions"], rule_id: Utf8, revision: U64, kind: Utf8, ordinal: U64, target: Utf8 true,
            target_revision: U64 true, alternative: I64 true),
    ]
}

fn rule(data: &mut Dataset, r: &Rule) -> std::io::Result<()> {
    let id = Text(&r.id);
    let revision = U64(r.revision);

    let [kind, n, b, file, start, end] = match r.value {
        Content::Integer(n) => [Text("integer"), I64(n), Null, Null, Null, Null],
        Content::Boolean(b) => [Text("boolean"), Null, Bool(b), Null, Null, Null],
        Content::Expression { file, start, end } => [
            Text("expression"),
            Null,
            Null,
            U64(file.into()),
            U64(start.into()),
            U64(end.into()),
        ],
        Content::Unresolved => [Text("unresolved"), Null, Null, Null, Null, Null],
    };

    data.push(
        0,
        &[
            id,
            revision,
            Text(&r.target),
            Text(&r.category),
            Text(&r.statement),
            Text(&r.unit),
            Text(&r.rationale),
            Text(&r.origin),
            U64(r.start),
            U64(r.end),
            U64(r.available),
            r.entity.map_or(Null, U64),
            r.information.map_or(Null, U64),
            r.private_to.map_or(Null, U64),
            U64(r.priority.into()),
            kind,
            n,
            b,
            file,
            start,
            end,
            r.calibration.as_deref().map_or(Null, Text),
            r.trust.expires.map_or(Null, U64),
            r.trust.withdrawn.map_or(Null, U64),
        ],
    )?;

    for (kind, items) in [("dependency", &r.dependencies), ("evidence", &r.evidence)] {
        for (i, s) in items.iter().enumerate() {
            let pin = if kind == "dependency" {
                r.trust.revisions.get(s).copied().map_or(Null, U64)
            } else {
                Null
            };

            data.push(1, &[id, revision, Text(kind), U64(i as u64), Text(s), pin, Null])?;
        }
    }

    for (i, (s, v)) in r.overrides.iter().enumerate() {
        data.push(
            1,
            &[
                id,
                revision,
                Text("override"),
                U64(i as u64),
                Text(s),
                U64(*v),
                Null,
            ],
        )?;
    }

    for (i, v) in r.alternatives.iter().enumerate() {
        data.push(
            1,
            &[
                id,
                revision,
                Text("alternative"),
                U64(i as u64),
                Null,
                Null,
                I64(*v),
            ],
        )?;
    }

    Ok(())
}

pub fn catalogue(o: &Options, w: &Workspace, bytes: &[u8], query: &str, rows: &[&Rule]) -> Result<()> {
    let Some(mut p) = o.open(rules().into(), vec![])? else {
        return Ok(());
    };

    for r in rows {
        rule(&mut p.data, r)?;
    }

    o.finish(
        p,
        "research",
        "completed",
        json!({"query":query,"sources":sources(w),"manifest_sha256":digest(bytes)}),
    )
}

pub fn save(
    o: &Options,
    w: &Workspace,
    bytes: &[u8],
    executable: &str,
    observations: Option<&str>,
    r: &Report,
) -> Result<()> {
    let mut schemas = Vec::from(rules());

    schemas.extend([
        table!("candidates", "Ranked threshold candidates", [ordinal], [], ordinal: U64, cut: I64, high: Bool,
            errors: U64, hint: Bool, selected: Bool, witness_input: I64 true, witness_outcome: Bool true),
        table!("domain", "Pinned discovery inputs", [ordinal], [], ordinal: U64, integer: I64),
        table!("scores", "Out-of-sample evaluation", [split], [], split: U64, as_of: U64, training: U64,
            null_prediction: Bool, misses: U64, null_misses: U64, family: U64, gain: F64, radius: F64 true,
            effective_sample_size: F64 true, beats_null: Bool, refuted: Bool, adapter: U64,
            disclosure: Utf8, method: Utf8, fingerprint: Utf8, alpha: F64, scope: Utf8, equivalence_margin: F64 true, equivalent_loss: Bool true),
        table!("training", "Training vintages", [ordinal], ["scores"], ordinal: U64, event: U64, available: U64,
            revision: U64, integer: I64 true),
        table!("holdout", "Predictions and joined point-in-time vintages", [ordinal], ["scores"], ordinal: U64,
            decision: U64, predicted: Bool, observed: Bool, feature_event: U64, feature_available: U64,
            feature_revision: U64, feature: I64 true, label_event: U64, label_available: U64, label_revision:
            U64, label: I64 true),
        table!("excluded", "Excluded decision ticks", [ordinal], ["scores"], ordinal: U64, decision: U64),
        table!("blocks", "Declared independent blocks", [ordinal], ["scores"], ordinal: U64, block: U64),
        table!("looks", "Planned stopping schedule and reached bounds", [ordinal], ["scores"],
            ordinal: U64, decisions: U64, gain: F64 true, radius: F64 true),
    ]);

    let Some(mut p) = o.open(schemas, vec![])? else {
        return Ok(());
    };

    let data = &mut p.data;

    for a in &r.assumptions {
        rule(data, a)?;
    }

    for (i, c) in r.ranked.iter().enumerate() {
        data.push(
            2,
            &[
                U64(i as u64),
                I64(c.mechanism.cut),
                Bool(c.mechanism.high),
                U64(c.errors as u64),
                Bool(c.hint),
                Bool(r.selected == Some(c.mechanism)),
                c.witness.map_or(Null, |w| I64(w.0)),
                c.witness.map_or(Null, |w| Bool(w.1)),
            ],
        )?;
    }

    for (i, v) in r.domain.iter().enumerate() {
        data.push(3, &[U64(i as u64), I64(*v)])?;
    }

    let status = if let Status::Evaluated(s) = &r.status {
        data.push(
            4,
            &[
                U64(s.split),
                U64(s.as_of),
                U64(s.training as u64),
                Bool(s.null_prediction),
                U64(s.misses as u64),
                U64(s.null_misses as u64),
                U64(s.family as u64),
                F64(s.gain),
                s.radius.map_or(Null, F64),
                s.effective_sample_size.map_or(Null, F64),
                Bool(s.beats_null),
                Bool(s.refuted),
                U64(s.adapter.into()),
                Text(r.disclosure.into()),
                Text(r.score_method),
                Text(&r.fingerprint),
                F64(r.alpha),
                Text(r.claim_scope),
                r.equivalence_margin.map_or(Null, F64),
                r.equivalent_loss.map_or(Null, Bool),
            ],
        )?;

        for (i, v) in s.training_vintages.iter().enumerate() {
            data.push(
                5,
                &[
                    U64(i as u64),
                    U64(v.event),
                    U64(v.available),
                    U64(v.revision),
                    v.value.map_or(Null, I64),
                ],
            )?;
        }

        for (i, j) in s.holdout.iter().enumerate() {
            let (f, l) = (j.feature, j.label);

            data.push(
                6,
                &[
                    U64(i as u64),
                    U64(j.decision),
                    Bool(j.predicted),
                    Bool(j.observed),
                    U64(f.event),
                    U64(f.available),
                    U64(f.revision),
                    f.value.map_or(Null, I64),
                    U64(l.event),
                    U64(l.available),
                    U64(l.revision),
                    l.value.map_or(Null, I64),
                ],
            )?;
        }

        for (i, v) in s.excluded.iter().enumerate() {
            data.push(7, &[U64(i as u64), U64(*v)])?;
        }

        for (i, v) in s.independent_blocks.iter().flatten().enumerate() {
            data.push(8, &[U64(i as u64), U64(*v)])?;
        }

        for (i, &count) in r.planned_looks.iter().enumerate() {
            let look = s.looks.get(i);

            data.push(
                9,
                &[
                    U64(i as u64),
                    U64(count as u64),
                    look.map_or(Null, |row| F64(row.gain)),
                    look.map_or(Null, |row| F64(row.radius)),
                ],
            )?;
        }

        json!({"Evaluated":{"missing":s.missing}})
    } else {
        json!(r.status)
    };

    let metadata = json!({
        "status":status,
        "module":r.module,
        "model":r.model,
        "input":r.input,
        "output":r.output,
        "context":r.context,
        "method":r.method,
        "method_version":r.method_version,
        "engine":r.engine,
        "budget":r.budget,
        "prior_trials":r.prior_trials,
        "claim_scope":r.claim_scope,
        "registration":r.registration,
        "disclosure":r.disclosure,
        "planned_looks":r.planned_looks,
        "fits":r.fits,
        "feature_fits":r.feature_fits,
        "memberships":r.memberships,
        "generated_source_sha256":r.source.as_ref().map(|s| digest(s.as_bytes())),
        "score_method":r.score_method,
        "family":r.family,
        "duplicates":r.duplicates,
        "alpha":r.alpha,
        "equivalence_margin":r.equivalence_margin,
        "equivalent_loss":r.equivalent_loss,
        "proxy":r.proxy,
        "vintage":r.vintage,
        "fingerprint":r.fingerprint,
        "output_dependencies":r.output_dependencies,
        "contract_dependencies":r.contract_dependencies,
        "sources":sources(w),
        "manifest_sha256":digest(bytes),
        "observations_sha256":observations,
        "executable_sha256":executable
    });

    o.finish(p, "research", "completed", metadata)
}

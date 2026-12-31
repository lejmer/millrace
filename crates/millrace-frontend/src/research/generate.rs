use super::{Backend, Content, E, Issue, Job, ResearchEvidence, SourceSpan, Threshold, Workspace};
use millrace_source::{SourceRevision, SourceSnapshot};
use millrace_studies::study::{Budget, Finding, run};
use sha2::{Digest, Sha256};
use std::fmt::Write;

pub(super) fn checked(
    w: &Workspace,
    module: &str,
    job: &Job,
    provenance: &ResearchEvidence,
    t: Threshold,
    backend: &dyn Backend,
    site: SourceSpan,
) -> Result<String, Issue> {
    let bad = || Issue::new(site, E::InvalidCall);
    let doc = w.source(site.source().file).ok_or_else(bad)?;
    let mut text = doc.text().trim_end().to_owned();
    let input = &job.input;
    let output = &job.output;
    let cut = t.cut;
    let rules = &provenance.assumptions;

    // Identify the mechanism's active premises independently of the
    // held-out outcomes. Only a verified replay can validate the link.
    let mut origin = Sha256::new().chain_update(b"millrace.generated-mechanism.v1");

    bincode::serialize_into(&mut origin, &(module, &job.context, rules, &provenance.fits)).map_err(|_| bad())?;

    let origin = origin.finalize();

    let cmp = if t.high {
        ">="
    } else {
        "<"
    };

    writeln!(
        text,
        "

// Mechanism only. Verify against the research bundle before relying on its premises.
// Premises SHA-256 {origin:x}
model DiscoveredProxy
{{
    in signal_value: int;
    def forecast = signal_value {cmp} {cut};
    out forecast: bool;
}}"
    )
    .unwrap();

    writeln!(text, "\nscenario GeneratedPopulation\n{{\n    model subject: {};", job.model).unwrap();

    for rule in rules {
        match rule.value {
            Content::Integer(n) => writeln!(text, "    bind subject.{} = {n};", rule.target).unwrap(),
            Content::Boolean(v) => writeln!(text, "    bind subject.{} = {v};", rule.target).unwrap(),
            Content::Expression { .. } => {}
            Content::Unresolved => return Err(bad()),
        }
    }

    text.push_str("}\n");

    let domain = job.domain.iter().map(i64::to_string).collect::<Vec<_>>().join(", ");

    for (name, test, expect) in [("AboveCut", ">=", t.high), ("BelowCut", "<", !t.high)] {
        writeln!(
            text,
            "
hyp {name}
{{
    using GeneratedPopulation;
    domain subject.{input} in {{ {domain} }};
    given subject.{input} {test} {cut};
    expect subject.{output} == {expect};
    find counterexample;
}}"
        )
        .unwrap();
    }

    let old = doc.revision();

    let rev = SourceRevision {
        file: old.file,
        revision: old.revision.checked_add(1).ok_or_else(bad)?,
    };

    let next = w
        .update(SourceSnapshot::new(rev, "<discovery>", text.as_str()).map_err(|_| bad())?)
        .map_err(|_| bad())?;

    if next.parse(old.file, &|| false).unwrap().unwrap().diagnostics.has_errors()
        || next.index(&|| false).unwrap().diagnostics.has_errors()
    {
        return Err(bad());
    }

    let proxy = next.model(module, "DiscoveredProxy", &|| false).unwrap().ok_or_else(bad)?;
    let proxy = proxy.as_ref().as_ref().map_err(Clone::clone)?;
    let port = proxy.ports["signal_value"].0;
    let root = proxy.outputs["forecast"].0;
    let program = millrace_studies::ModelProgram::compile(proxy, &[root], site)?;
    let prepared = program.prepare(backend)?;
    let mut worker = prepared.worker();
    let mut row = std::collections::BTreeMap::new();

    for &x in &job.domain {
        row.insert(port, millrace_runtime::Cell::Int(x));

        if worker.evaluate(&row)?[&root] != millrace_runtime::Cell::Bool(t.predict(x)) {
            return Err(bad());
        }
    }

    let mut checked = 0;

    for name in ["AboveCut", "BelowCut"] {
        let study = next.study(module, name, &|| false).unwrap().ok_or_else(bad)??;
        let evidence = run(study.model(), &study.study, backend, Budget::default())?;

        if !matches!(evidence.finding, Finding::Entailed) {
            return Err(bad());
        }

        checked += evidence.cases.len();
    }

    if checked != job.domain.len() {
        return Err(bad());
    }

    Ok(text)
}

//! Study v1. A JSON document and JSON Lines contain the same metadata,
//! ordered observations and final summary, with at most one proof in flight.
use super::{Capability, Form, Item, Request, Result, Summary, View};
use crate::presentation::{data::ty, machine::Stream};
use millrace::{
    BoundModel,
    study::{Finding, Inputs, Producer, Trial},
};
use millrace_diagnostics::Issue;
use millrace_protocol::study::{Scalar, annotated_step, scalar};
use serde::{Serialize, Serializer, ser::SerializeMap};
use serde_json::{Value, json};
use std::io::Write;

fn producer(p: &Producer) -> Value {
    match p {
        Producer::Observation { query, evidence } => json!({
            "observation": &*query.source.name,
            "column": query.column.map(|id|id.0),
            "partition":query.partition.as_ref().map(|p|json!({
                "sample":&*p.sample,
                "name":&*p.name,
                "role":p.purpose.name(),
                "start":p.start,
                "end":p.end,
            })),
            "ticks_per_second":query.source.frequency.hz(),
            "known_at":query.decision,
            "asof":query.event,
            "reading":evidence.as_ref().map(|r|json!({
                "value": scalar(&r.value),
                "event":(r.observations.len()==1).then(||r.observations[0].event),
                "sequence":(r.observations.len()==1).then(||r.observations[0].sequence),
                "available":r.observations.iter().map(|o|o.available).max(),
                "revision":(r.observations.len()==1).then(||r.observations[0].revision),
                "observations":r.observations.iter().map(|o|json!({
                    "event":o.event,
                    "sequence":o.sequence,
                    "available":o.available,
                    "revision":o.revision,
                })).collect::<Vec<_>>(),
                "fingerprint":r.fingerprint,
            })),
        }),
        Producer::Fixed(v) => json!({"fixed":scalar(v)}),
        Producer::Intervention { baseline, treatment } => {
            json!({"baseline":scalar(baseline),"treatment":scalar(treatment)})
        }
        Producer::Interval { lo, hi, inclusive } => json!({"lo":scalar(lo),"hi":scalar(hi),"inclusive":inclusive}),
        Producer::Set(values) => json!({"set":values.iter().map(scalar).collect::<Vec<_>>()}),
    }
}

pub(super) fn metadata(v: &View<'_>, finding: &Finding) -> Value {
    let s = v.study;

    let kind = match s.form {
        Form::Experiment => "experiment",
        Form::Query => "query",
        Form::Hypothesis => "hypothesis",
    };

    let request = match s.request {
        Request::Record => "record",
        Request::Derive(_) => "derive",
        Request::Counterexample => "counterexample",
        Request::Supports => "supports",
        Request::Prove => "prove",
    };

    let capability = match v.capability {
        Capability::GuardedThreshold => "guarded_threshold",
        Capability::ExactFinite => "exact_finite",
        Capability::CounterexampleOnly => "counterexample_only",
        Capability::ConditionalPartition => "conditional_partition",
    };

    let inputs: Value = v
        .model
        .ports
        .iter()
        .map(|(k, (id, t))| {
            let p = s.producers.get(id).map(|(p, _)| producer(p));

            (k.clone(), json!({"id":id.0,"type":ty(t),"producer":p}))
        })
        .collect();

    let outputs: Value = v
        .model
        .outputs
        .iter()
        .map(|(k, (id, t))| (k.clone(), json!({"id":id.0,"type":ty(t)})))
        .collect();

    let premises: Vec<_> = v
        .model
        .premises
        .iter()
        .map(|(name, p)| {
            json!({
                "name":name,"category":p.category,"revision":p.revision,"origin":p.origin,"source":v.text(p.definition)
            })
        })
        .collect();

    let filters: Vec<_> = s.filters.iter().map(|t| v.text(t.site)).collect();

    let conditions: Vec<_> = s
        .guards
        .iter()
        .map(|t| v.text(t.site))
        .chain(s.requirements.iter().map(|o| v.text(o.predicate.site)))
        .chain(s.information.iter().map(|i| v.text(i.site)))
        .collect();

    let candidates: Vec<_> = s
        .candidates
        .iter()
        .map(|c| json!({"name":c.name,"revision":c.revision,"source":v.text(c.predicate.site)}))
        .collect();

    let scenarios: Vec<_> = s
        .inclusions
        .iter()
        .map(|(sym, _)| format!("{}.{}", sym.module, sym.name))
        .collect();

    let records: Vec<_> = s.records.iter().map(|r| &r.0).collect();
    let source = v.w.source(s.site.source().file).expect("bound source");

    let parameter = if let Finding::Derived(d) = finding {
        d.parameter.map(|id| v.port(id))
    } else {
        None
    };

    let variable = if let Request::Derive(i) = s.request {
        Some(v.port(i))
    } else {
        None
    };

    json!({
        "module":v.module,"name":v.name,"kind":kind,"request":request,"capability":capability,
        "source":{"path":source.origin(),"bytes":[s.declaration.range().start,s.declaration.range().end]},
        "scenario":scenarios,"model":format!("{}.{}",s.model.module,s.model.name),"instance":s.instance,
        "inputs":inputs,"outputs":outputs,"records":records,"given":filters,"target":s.target.map(|t|v.text(t.site)),
        "conditions":conditions,
        "variable":variable,"parameter":parameter,"candidates":candidates,"premises":premises,"resumed":v.resumed,
        "limits":{"steps":v.budget.steps,"branches":v.budget.subsets,"cases":v.budget.cases}
    })
}

struct Bindings<'a>(&'a BoundModel, &'a Inputs);

impl Serialize for Bindings<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        let mut map = s.serialize_map(None)?;

        for (name, (id, _)) in &self.0.ports {
            if let Some(value) = self.1.get(id) {
                map.serialize_entry(name, &Scalar::from(*value))?;
            }
        }

        map.end()
    }
}

struct Outputs<'a>(&'a BoundModel, &'a Trial);

impl Serialize for Outputs<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        let mut map = s.serialize_map(None)?;

        for (name, (id, _)) in &self.0.outputs {
            if let Some(value) = self.1.outputs.get(id) {
                map.serialize_entry(name, &Scalar::from(*value))?;
            }
        }

        map.end()
    }
}

#[derive(Serialize)]
struct Arm<'a> {
    inputs: Bindings<'a>,
    outputs: Outputs<'a>,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Observation<'a> {
    Case {
        index: usize,
        baseline: Arm<'a>,
        treatment: Option<Arm<'a>>,
    },
    Step {
        index: usize,
        step: Value,
    },
    Support {
        consistency: usize,
        removals: &'a [(usize, usize)],
        witnesses: Vec<Value>,
    },
}

pub struct Machine(Stream);

impl Machine {
    pub fn new(lines: bool) -> Self {
        Self(Stream::new(lines))
    }

    pub fn begin(&self, out: &mut impl Write, v: &View<'_>, finding: &Finding) -> Result<()> {
        self.0.begin(out, "study", &metadata(v, finding))?;

        Ok(())
    }

    fn emit(&mut self, out: &mut impl Write, item: Observation<'_>) -> Result<()> {
        self.0.emit(out, item)?;

        Ok(())
    }

    pub fn item(&mut self, out: &mut impl Write, v: &View<'_>, item: Item<'_>) -> Result<()> {
        match item {
            Item::Case(index, c) => {
                fn named<'a>(model: &'a BoundModel, trial: &'a Trial) -> Arm<'a> {
                    Arm {
                        inputs: Bindings(model, &trial.inputs),
                        outputs: Outputs(model, trial),
                    }
                }

                let arm = |t| named(v.model, t);

                self.emit(
                    out,
                    Observation::Case {
                        index,
                        baseline: arm(&c.baseline),
                        treatment: c.treatment.as_ref().map(arm),
                    },
                )?;
            }
            Item::Derivation(d) => {
                for (index, s) in d.steps.iter().enumerate() {
                    let evidence = annotated_step(s, |id| v.literal(id), |id| v.expression(id));

                    self.emit(out, Observation::Step { index, step: evidence })?;
                }
            }
            Item::Proof(proof, source) => {
                let witnesses = std::iter::once(proof.consistency)
                    .chain(proof.removals.iter().map(|&(_, i)| i))
                    .map(|row| {
                        let inputs = source.inputs(row).expect("verified witness");

                        json!({"row":row,"inputs":Bindings(v.model,&inputs)})
                    })
                    .collect();

                self.emit(
                    out,
                    Observation::Support {
                        consistency: proof.consistency,
                        removals: &proof.removals,
                        witnesses,
                    },
                )?;
            }
        }

        Ok(())
    }

    pub fn finish(self, out: &mut impl Write, summary: &Summary, diagnostics: &[Issue]) -> Result<()> {
        let codes: Vec<_> = diagnostics.iter().map(|d| d.kind.code()).collect();
        let mut result = json!(summary);

        result["diagnostics"] = json!(codes);

        self.0.finish(out, result)?;

        Ok(())
    }
}

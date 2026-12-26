//! Study v1. A JSON document and JSON Lines contain the same metadata,
//! ordered observations and final summary, with at most one proof in flight.
use super::{Capability, Form, Item, Request, Result, Summary, View};
use crate::presentation::{VERSION, line};
use millrace::{
    BoundModel,
    study::{Finding, Inputs, Producer, Trial},
};
use millrace_diagnostics::Issue;
use millrace_protocol::study::{Scalar, step};
use millrace_symbols::{Domain, ScalarValue, Type};
use serde::{Serialize, Serializer, ser::SerializeMap};
use serde_json::{Value, json};
use std::io::Write;

fn ty(t: &Type) -> Value {
    let Type::Number(domain, measure) = t else {
        return json!({"domain":if matches!(t,Type::Bool) {"bool"} else {"non_scalar"}});
    };

    let domain = match domain {
        Domain::Int => "int",
        Domain::Rational => "rational",
        Domain::Real => "real",
        Domain::Complex => "complex",
        Domain::ExactComplex => "exact_complex",
    };

    let basis: Vec<_> = measure
        .0
        .iter()
        .map(|(b, p)| {
            json!({
                "unit":&*b.identity,"dimension":&*b.dimension,"power":p,"scale":b.scale
            })
        })
        .collect();

    json!({"domain":domain,"basis":basis,"scale":measure.scale()})
}

fn scalar(v: &ScalarValue) -> Scalar {
    match *v {
        ScalarValue::Integer(i) => Scalar::Int(i),
        ScalarValue::Boolean(b) => Scalar::Bool(b),
        ScalarValue::Ratio { numerator, denominator } => Scalar::Ratio([numerator, denominator]),
    }
}

fn producer(p: &Producer) -> Value {
    match p {
        Producer::Fixed(v) => json!({"fixed":scalar(v)}),
        Producer::Intervention { baseline, treatment } => {
            json!({"baseline":scalar(baseline),"treatment":scalar(treatment)})
        }
        Producer::Interval { lo, hi, inclusive } => json!({"lo":scalar(lo),"hi":scalar(hi),"inclusive":inclusive}),
        Producer::Set(values) => json!({"set":values.iter().map(scalar).collect::<Vec<_>>()}),
    }
}

fn metadata(v: &View<'_>, finding: &Finding) -> Value {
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

pub struct Machine {
    lines: bool,
    first: bool,
}

impl Machine {
    pub fn new(lines: bool) -> Self {
        Self { lines, first: true }
    }

    pub fn begin(&self, out: &mut impl Write, v: &View<'_>, finding: &Finding) -> Result<()> {
        let metadata = metadata(v, finding);

        if self.lines {
            line(out, &json!({"v":VERSION,"event":"study","metadata":metadata}))?;
        } else {
            write!(
                out,
                "{{\"v\":{VERSION},\"command\":\"study\",\"metadata\":{metadata},\"items\":["
            )?;
        }

        Ok(())
    }

    fn emit(&mut self, out: &mut impl Write, item: Observation<'_>) -> Result<()> {
        if self.lines {
            #[derive(Serialize)]
            struct Record<'a> {
                v: u32,
                event: &'static str,
                item: Observation<'a>,
            }

            line(out, &Record { v: VERSION, event: "result", item })?;
        } else {
            if !self.first {
                out.write_all(b",")?;
            }

            self.first = false;
            serde_json::to_writer(out, &item).map_err(std::io::Error::other)?;
        }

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
                    let mut evidence = step(s);

                    match s.operand {
                        millrace::OperandIr::Input(id) => {
                            if let Some(value) = v.literal(id) {
                                evidence["literal"] = json!(scalar(&value));
                            }
                        }
                        millrace::OperandIr::Expression(id) => {
                            if let Some(text) = v.expression(id) {
                                evidence["source"] = json!(text);
                            }
                        }
                    }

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

        if self.lines {
            line(out, &json!({"v":VERSION,"event":"summary","summary":result}))?;
        } else {
            writeln!(out, "],\"summary\":{result}}}")?;
        }

        Ok(())
    }
}

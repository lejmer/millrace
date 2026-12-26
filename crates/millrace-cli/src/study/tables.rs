use super::{Finding, Item, Outcome, Result, Summary, View, machine};
use crate::dataset::{Options, sources};
use millrace::{Cell as Value, DerivationRule as Rule, OpenReason, OperandIr, Relation};
use millrace_diagnostics::Issue;
use millrace_export::Publication;
use millrace_results::{
    Cell::{self, *},
    table,
};
use serde_json::json;

pub struct Tables {
    output: Option<Publication>,
    next: u64,
    pub resumed_from: Option<String>,
    pub checkpoint: Option<String>,
}

fn scalar(v: Value) -> [Cell<'static>; 3] {
    match v {
        Value::Bool(b) => [Null, Null, Bool(b)],
        Value::Int(i) => [I64(i), Null, Null],
        Value::Ratio(q) => [I64(q.numerator()), I64(q.denominator()), Null],
    }
}

fn operand(o: OperandIr) -> [Cell<'static>; 2] {
    match o {
        OperandIr::Input(i) => [Text("input"), U64(i.0)],
        OperandIr::Expression(i) => [Text("expression"), U64(i.0)],
    }
}

impl Tables {
    pub fn new(o: &Options) -> Result<Self> {
        let mut tables = Self {
            output: None,
            next: 0,
            resumed_from: None,
            checkpoint: None,
        };

        if o.destination.is_none() {
            return Ok(tables);
        }

        tables.output = o.open(
            vec![
                table!("cases", "Evaluated trial arms", [case_id, arm], [], case_id: U64, arm: Utf8),
                table!("bindings", "Trial port values", [case_id, arm, role, name], ["cases"], case_id: U64, arm:
                Utf8, role: Utf8, name: Utf8, integer: I64 true, denominator: I64 true, boolean: Bool true),
                table!("supports", "Minimal support proofs in this segment", [support_id], [], support_id: U64,
                consistency: U64),
                table!("removals", "Removal counterexamples", [support_id, candidate], ["supports"], support_id: U64,
                candidate: U64, name: Utf8, witness: U64),
                table!("witnesses", "Proof input values by witness ordinal, consistency first", [support_id, ordinal,
                name], ["removals"], support_id: U64, ordinal: U64, witness: U64, name: Utf8, integer: I64
                true, denominator: I64 true, boolean: Bool true),
                table!("derivation", "Exact affine bounds and proof edges", [step_id], [], step_id: U64, operand:
                Utf8, operand_id: U64, relation: Utf8, offset: I64, offset_denominator: I64, coefficient: I64,
                coefficient_denominator: I64, rule: Utf8, first_step: U64 true, second_step: U64 true, guard:
                Utf8 true, guard_id: U64 true, known: Bool true, reason: Utf8 true, source: Utf8 true,
                literal: I64 true, denominator: I64 true, boolean: Bool true),
            ],
            vec![],
        )?;

        Ok(tables)
    }

    pub fn item(&mut self, v: &View<'_>, item: Item<'_>) -> Result<()> {
        let Some(p) = &mut self.output else {
            return Ok(());
        };

        let data = &mut p.data;

        match item {
            Item::Case(index, c) => {
                let id = U64(index as u64);

                for (arm, t) in [
                    ("baseline", Some(&c.baseline)),
                    ("treatment", c.treatment.as_ref()),
                ] {
                    let Some(t) = t else {
                        continue;
                    };

                    data.push(0, &[id, Text(arm)])?;

                    if !data.selected(1) {
                        continue;
                    }

                    for (name, (port, _)) in &v.model.ports {
                        if let Some(value) = t.inputs.get(port) {
                            let [n, d, b] = scalar(*value);

                            data.push(1, &[id, Text(arm), Text("input"), Text(name), n, d, b])?;
                        }
                    }

                    for (name, (root, _)) in &v.model.outputs {
                        if let Some(value) = t.outputs.get(root) {
                            let [n, d, b] = scalar(*value);

                            data.push(1, &[id, Text(arm), Text("output"), Text(name), n, d, b])?;
                        }
                    }
                }
            }
            Item::Proof(proof, source) => {
                let id = U64(self.next);

                self.next += 1;
                data.push(2, &[id, U64(proof.consistency as u64)])?;

                for &(j, i) in &proof.removals {
                    data.push(
                        3,
                        &[
                            id,
                            U64(j as u64),
                            Text(&v.study.candidates[j].name),
                            U64(i as u64),
                        ],
                    )?;
                }

                if !data.selected(4) {
                    return Ok(());
                }

                let rows = std::iter::once(proof.consistency).chain(proof.removals.iter().map(|p| p.1));

                for (ordinal, i) in rows.enumerate() {
                    let inputs = source.inputs(i).expect("verified witness");

                    for (name, (port, _)) in &v.model.ports {
                        if let Some(value) = inputs.get(port) {
                            let [n, d, b] = scalar(*value);

                            data.push(4, &[id, U64(ordinal as u64), U64(i as u64), Text(name), n, d, b])?;
                        }
                    }
                }
            }
            Item::Derivation(d) => {
                if !data.selected(5) {
                    return Ok(());
                }

                for (index, s) in d.steps.iter().enumerate() {
                    let [op, i] = operand(s.operand);

                    let relation = match s.relation {
                        Relation::AtLeast => ">=",
                        Relation::AtMost => "<=",
                        Relation::Less => "<",
                        Relation::Greater => ">",
                    };

                    let a = s.bound.offset;
                    let b = s.bound.coefficient;

                    let mut row = [
                        U64(index as u64),
                        op,
                        i,
                        Text(relation),
                        I64(a.numerator()),
                        I64(a.denominator()),
                        I64(b.numerator()),
                        I64(b.denominator()),
                        Null,
                        Null,
                        Null,
                        Null,
                        Null,
                        Null,
                        Null,
                        Null,
                        Null,
                        Null,
                        Null,
                    ];

                    row[8] = Text(match s.rule {
                        Rule::Input => "input",
                        Rule::Known(b) => {
                            row[13] = Bool(b);

                            "known"
                        }
                        Rule::Equivalent(first) => {
                            row[9] = U64(first as u64);

                            "equivalent"
                        }
                        Rule::Both(first, second) | Rule::Either(first, second) => {
                            row[9] = U64(first as u64);
                            row[10] = U64(second as u64);

                            if matches!(s.rule, Rule::Either(..)) {
                                "either"
                            } else {
                                "both"
                            }
                        }
                        Rule::Select { guard, when_true, when_false } => {
                            row[9] = U64(when_true as u64);
                            row[10] = U64(when_false as u64);
                            row[11..13].copy_from_slice(&operand(guard));

                            "select"
                        }
                        Rule::Open(why) => {
                            row[14] = Text(match why {
                                OpenReason::Arithmetic(_) => "arithmetic",
                                OpenReason::UnknownSign => "sign",
                                OpenReason::NonAffine => "non_affine",
                                OpenReason::SymbolicRounding => "rounding",
                                OpenReason::Unsupported => "unsupported",
                                OpenReason::StepLimit => "limit",
                            });

                            "open"
                        }
                    });

                    match s.operand {
                        OperandIr::Input(i) => {
                            use millrace_symbols::ScalarValue;

                            match v.literal(i) {
                                Some(ScalarValue::Integer(n)) => row[16] = I64(n),
                                Some(ScalarValue::Boolean(b)) => row[18] = Bool(b),
                                Some(ScalarValue::Ratio { numerator, denominator }) => {
                                    row[16] = I64(numerator);
                                    row[17] = I64(denominator);
                                }
                                None => {}
                            }
                        }
                        OperandIr::Expression(i) => row[15] = v.expression(i).map_or(Null, Text),
                    }

                    data.push(5, &row)?;
                }
            }
        }

        Ok(())
    }

    pub fn finish(
        self,
        o: &Options,
        v: &View<'_>,
        finding: &Finding,
        summary: &Summary,
        issues: &[Issue],
    ) -> Result<()> {
        let Some(p) = self.output else {
            return Ok(());
        };

        let mut metadata = machine::metadata(v, finding);

        metadata["sources"] = sources(v.w);
        metadata["resumed_from_sha256"] = json!(self.resumed_from);
        metadata["checkpoint_sha256"] = json!(self.checkpoint);
        metadata["summary"] = json!(summary);
        metadata["diagnostics"] = json!(issues.iter().map(|i| i.kind.code()).collect::<Vec<_>>());

        let status = if summary.finding == Outcome::Partial {
            "partial"
        } else {
            "completed"
        };

        o.finish(p, "study", status, metadata)
    }
}

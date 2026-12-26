//! Describe the compiled selection without preparing or executing a worker.
use super::Report;
use millrace::{BinaryOperator, BoundModel, ExecutionPlan, InputId, ModelProgram, PlanOperand, PlanOperation};
use millrace_messages::Label as L;
use millrace_symbols::{BindingSource, ScalarValue};
use serde::Serialize;
use serde_json::json;
use std::{
    collections::BTreeMap,
    fmt::{self, Display},
    io::{self, Write},
};

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Operand<'a> {
    Step(usize),
    Port(&'a str),
    Column(u64),
    Bool(bool),
    Int(i64),
    Ratio([i64; 2]),
}

impl Display for Operand<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Step(n) => write!(f, "%{n}"),
            Self::Port(name) => f.write_str(name),
            Self::Column(n) => write!(f, "$ {}", n),
            Self::Bool(b) => b.fmt(f),
            Self::Int(i) => i.fmt(f),
            Self::Ratio([n, d]) => write!(f, "{n}/{d}"),
        }
    }
}

struct Graph<'a> {
    plan: &'a ExecutionPlan,
    ports: BTreeMap<InputId, &'a str>,
}

impl<'a> Graph<'a> {
    fn operand(&self, operand: PlanOperand) -> Operand<'a> {
        let input = match operand {
            PlanOperand::Result(step) => return Operand::Step(step.index()),
            PlanOperand::Input(slot) => self.plan.inputs()[slot.index()],
        };

        if let Some(&name) = self.ports.get(&input.id) {
            return Operand::Port(name);
        }

        match input.binding.source {
            BindingSource::Column(id) => Operand::Column(id.0),
            BindingSource::Fixed(value) => match value {
                ScalarValue::Integer(i) => Operand::Int(i),
                ScalarValue::Boolean(b) => Operand::Bool(b),
                ScalarValue::Ratio { numerator, denominator } => Operand::Ratio([numerator, denominator]),
            },
        }
    }

    fn operation(&self, op: PlanOperation) -> (&'static str, Vec<Operand<'a>>) {
        use BinaryOperator::*;

        match op {
            PlanOperation::Zero(_) => ("zero", vec![]),
            PlanOperation::One => ("one", vec![]),
            PlanOperation::Floor(a) => ("floor", vec![self.operand(a)]),
            PlanOperation::Branch { guard, when_true, when_false } => (
                "if",
                vec![
                    self.operand(guard),
                    self.operand(when_true),
                    self.operand(when_false),
                ],
            ),
            PlanOperation::Binary { op, left, right } => {
                let name = match op {
                    Add => "add",
                    Subtract => "subtract",
                    Multiply => "multiply",
                    Divide => "divide",
                    Max => "max",
                    Greater => "greater",
                };

                (name, vec![self.operand(left), self.operand(right)])
            }
        }
    }
}

impl Report<'_> {
    fn graph(&mut self, out: &mut impl Write, model: &BoundModel, plan: &ExecutionPlan) -> io::Result<()> {
        let paint = self.layout.paint;

        let graph = Graph {
            plan,
            ports: model.ports.iter().map(|(name, (id, _))| (*id, name.as_str())).collect(),
        };

        let outputs: BTreeMap<_, _> = model.outputs.iter().map(|(name, (id, _))| (*id, name.as_str())).collect();
        let width = plan.steps().len().to_string().len();

        for (id, step) in plan.steps().iter().enumerate() {
            let (operation, operands) = graph.operation(step.operation);

            let source = model.origins.get(&step.source).map(|site| self.location(*site));

            if let Some(s) = &mut self.stream {
                s.emit(
                    out,
                    json!({"kind":"step","id":id,"operation":operation,"operands":operands,"source":source}),
                )?;
            } else {
                write!(
                    out,
                    "    {}  {}  {}",
                    paint.name(format_args!("%{id:<width$}")),
                    paint.symbol("="),
                    paint.value(operation)
                )?;

                for arg in operands {
                    match arg {
                        Operand::Step(_) | Operand::Port(_) | Operand::Column(_) => {
                            write!(out, "  {}", paint.name(arg))?
                        }
                        _ => write!(out, "  {}", paint.value(arg))?,
                    }
                }

                if let Some(site) = source {
                    write!(out, "  {}  {}", paint.symbol("·"), paint.value(site))?;
                }

                writeln!(out)?;
            }
        }

        for output in plan.outputs() {
            let Some(name) = outputs.get(&output.root) else {
                continue;
            };

            let step = output.step.index();

            if let Some(s) = &mut self.stream {
                s.emit(out, json!({"kind":"publish","name":name,"step":step}))?;
            } else {
                writeln!(
                    out,
                    "    {}  {}  {}",
                    paint.name(format_args!("%{step:<width$}")),
                    paint.symbol("→"),
                    paint.name(name)
                )?;
            }
        }

        Ok(())
    }

    pub(super) fn plan(
        mut self,
        out: &mut impl Write,
        model: &BoundModel,
        program: &ModelProgram<'_>,
    ) -> io::Result<()> {
        let paint = self.layout.paint;

        if self.stream.is_none() {
            if self.quiet {
                return Ok(());
            }

            self.section(out, L::Plan)?;
        }

        if let Some(plan) = program.scalar_plan() {
            let count = plan.steps().len();

            if self.stream.is_none() {
                self.fields(out, &[(L::Operations, count.to_string())])?;
            }

            if self.stream.is_some() || self.verbose {
                self.graph(out, model, plan)?;
            }

            if let Some(s) = self.stream.take() {
                return s.finish(out, json!({"plan":"scalar","operations":count}));
            }
        } else if let Some(plan) = program.procedure_plan() {
            let instructions: usize = plan.routines.iter().map(|p| p.steps.len()).sum();

            if self.stream.is_none() {
                self.fields(
                    out,
                    &[
                        (L::ProcedurePlan, plan.routines.len().to_string()),
                        (L::Instructions, instructions.to_string()),
                    ],
                )?;
            }

            if let Some(mut stream) = self.stream.take() {
                for (id, routine) in plan.routines.iter().enumerate() {
                    let source = routine.steps.first().map(|(site, _)| self.location(*site));

                    stream.emit(out,json!({"kind":"routine","id":id,"name":&*routine.name,"instructions":routine.steps.len(),"source":source}))?;
                }

                return stream.finish(
                    out,
                    json!({"plan":"procedure","routines":plan.routines.len(),"instructions":instructions}),
                );
            } else if self.verbose {
                let names = self
                    .layout
                    .names(plan.routines.iter().enumerate().map(|(i, p)| format!("%{i}  {}", p.name)), 4);

                writeln!(out, "\n    {}", paint.header(self.locale.label(L::Instructions)))?;

                for (i, p) in plan.routines.iter().enumerate() {
                    write!(out, "    ")?;

                    let value = p.steps.len().to_string();

                    names.field(out, self.layout, 4, i, value.len(), paint.value(value))?;
                }
            }
        }

        if !self.verbose {
            writeln!(out, "    {}", paint.symbol(self.locale.label(L::Details)))?;
        }

        Ok(())
    }
}

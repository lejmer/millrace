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
    ) -> crate::driver::Result<()> {
        if let Some(mut tables) = self.tables.take() {
            tables.plan(model, program)?;
            tables.finish(self.options)?;
        }

        self.write_plan(out, model, program)?;

        Ok(())
    }

    fn write_plan(mut self, out: &mut impl Write, model: &BoundModel, program: &ModelProgram<'_>) -> io::Result<()> {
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
            self.layout.hint(out, 4, self.locale.label(L::PlanHint))?;
        }

        Ok(())
    }
}

pub(super) fn schemas() -> [millrace_results::Schema; 4] {
    use millrace_results::table;

    [
        table!("steps", "Scalar plan operations", [step_id], [], step_id: U64, operation: Utf8, file_id: U64
            true, start: U64 true, end: U64 true),
        table!("operands", "Scalar step arguments in evaluation order", [step_id, ordinal], ["steps",
            "bindings"], step_id: U64, ordinal: U64, kind: Utf8, source_step: U64 true, port: Utf8 true,
            column_id: U64 true, boolean: Bool true, integer: I64 true, denominator: I64 true),
        table!("roots", "Plan outputs", [name], ["steps", "bindings"], name: Utf8, step_id: U64),
        table!("routines", "Compiled procedures", [routine_id], [], routine_id: U64, name: Utf8, instructions:
            U64, file_id: U64 true, start: U64 true, end: U64 true),
    ]
}

impl super::tables::Tables {
    pub(super) fn plan(&mut self, model: &BoundModel, program: &ModelProgram<'_>) -> io::Result<()> {
        use super::tables::span;
        use millrace_results::Cell::*;

        let data = &mut self.output.data;

        if let Some(plan) = program.scalar_plan() {
            let graph = Graph {
                plan,
                ports: model.ports.iter().map(|(name, (id, _))| (*id, name.as_str())).collect(),
            };

            for (i, s) in plan.steps().iter().enumerate() {
                let id = U64(i as u64);

                let (op, args) = graph.operation(s.operation);

                let [file, start, end] = model.origins.get(&s.source).copied().map_or([Null; 3], span);

                data.push(2, &[id, Text(op), file, start, end])?;

                for (j, arg) in args.into_iter().enumerate() {
                    let mut row = [id, U64(j as u64), Null, Null, Null, Null, Null, Null, Null];

                    row[2] = Text(match arg {
                        Operand::Step(i) => {
                            row[3] = U64(i as u64);

                            "step"
                        }
                        Operand::Port(name) => {
                            row[4] = Text(name);

                            "port"
                        }
                        Operand::Column(i) => {
                            row[5] = U64(i);

                            "column"
                        }
                        Operand::Bool(b) => {
                            row[6] = Bool(b);

                            "bool"
                        }
                        Operand::Int(i) => {
                            row[7] = I64(i);

                            "int"
                        }
                        Operand::Ratio([n, d]) => {
                            row[7] = I64(n);
                            row[8] = I64(d);

                            "rational"
                        }
                    });

                    data.push(3, &row)?;
                }
            }

            let outputs: BTreeMap<_, _> = model.outputs.iter().map(|(name, (id, _))| (*id, name.as_str())).collect();

            for output in plan.outputs() {
                if let Some(name) = outputs.get(&output.root) {
                    data.push(4, &[Text(name), U64(output.step.index() as u64)])?;
                }
            }
        } else if let Some(plan) = program.procedure_plan() {
            for (i, r) in plan.routines.iter().enumerate() {
                let [file, start, end] = r.steps.first().map_or([Null; 3], |(s, _)| span(*s));

                data.push(
                    5,
                    &[
                        U64(i as u64),
                        Text(&r.name),
                        U64(r.steps.len() as u64),
                        file,
                        start,
                        end,
                    ],
                )?;
            }
        }

        Ok(())
    }
}

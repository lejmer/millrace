use millrace_core::{ColumnId, InputId, RootId, Source, ValueType};
use millrace_expressions::{Expression, Operand};
use millrace_model::{Input, Model};
use millrace_plan::{ExecutionPlan, InputSlot, Operation, PlanBuilder, PlanInput, StepId, Value};

use crate::CompileError;
use crate::index::Index;

// Avoid table growth on small models without reserving the whole model
// for a sparse query. Larger reachable graphs grow geometrically.
const INITIAL_CAPACITY_LIMIT: usize = 32;

/// Compile one selected result. Unrelated definitions may still be incomplete.
pub fn compile(model: &Model, root: RootId) -> Result<ExecutionPlan, CompileError> {
    compile_outputs(model, &[root])
}

/// Visit only reachable definitions, sharing their slots across all outputs.
/// Both arms are checked even though evaluation will demand only one.
pub fn compile_outputs(model: &Model, roots: &[RootId]) -> Result<ExecutionPlan, CompileError> {
    if roots.is_empty() {
        return Err(CompileError::EmptyOutputs);
    }
    let mut compiler = Compiler {
        plan: PlanBuilder::with_capacity(
            model.input_count().min(INITIAL_CAPACITY_LIMIT),
            model.definition_count().min(INITIAL_CAPACITY_LIMIT),
            roots.len(),
        ),
        ..Compiler::default()
    };
    let mut outputs = Index::default();
    for &root in roots {
        if outputs.get(root).is_some() {
            return Err(CompileError::DuplicateOutput(root));
        }
        outputs.insert(root, ());
        let value = compiler.visit(model, root)?;
        compiler
            .plan
            .output(value)
            .expect("compiler emitted this step");
    }
    Ok(compiler.plan.finish().expect("at least one output"))
}

#[derive(Default)]
struct Compiler {
    plan: PlanBuilder,
    inputs: Index<InputId, InputSlot>,
    columns: Index<ColumnId, (InputId, ValueType)>,
    // None marks an open definition on the active dependency path.
    results: Index<RootId, Option<StepId>>,
    work: Vec<Task>,
}

enum Task {
    Visit(RootId),
    Read(RootId, InputId),
    Emit(RootId, Expression),
}

impl Compiler {
    // An explicit stack keeps generated models independent of host stack depth.
    fn visit(&mut self, model: &Model, output: RootId) -> Result<StepId, CompileError> {
        self.work.push(Task::Visit(output));
        while let Some(task) = self.work.pop() {
            match task {
                Task::Visit(root) => {
                    match self.results.get(root) {
                        Some(Some(_)) => continue,
                        Some(None) => return Err(CompileError::Cycle(root)),
                        None => {}
                    }
                    let expression = *model
                        .expression(root)
                        .ok_or(CompileError::UnknownRoot(root))?;
                    if let Expression::Custom { id, version, .. } = expression {
                        return Err(CompileError::Unsupported { root, id, version });
                    }
                    self.results.insert(root, None);
                    self.work.push(Task::Emit(root, expression));
                    for operand in expression.operands().rev() {
                        self.work.push(match operand {
                            Operand::Input(id) => Task::Read(root, id),
                            Operand::Result(id) => Task::Visit(id),
                        });
                    }
                }
                Task::Read(root, input) => self.bind(model, root, input)?,
                Task::Emit(root, expression) => {
                    let operation = self.lower(expression);
                    let step = self.plan.push(root, operation).map_err(|reason| {
                        CompileError::Invalid {
                            root,
                            assumption: None,
                            reason,
                        }
                    })?;
                    self.results.insert(root, Some(step));
                }
            }
        }
        Ok(self.results.get(output).flatten().expect("visited output"))
    }

    fn bind(&mut self, model: &Model, root: RootId, input: InputId) -> Result<(), CompileError> {
        if self.inputs.get(input).is_some() {
            return Ok(());
        }
        let declaration = model
            .input(input)
            .ok_or(CompileError::UnboundInput { root, input })?;
        let (binding, assumption) = match declaration {
            Input::Direct(binding) => (binding, None),
            Input::Assumption(id) => {
                let premise = model
                    .assumptions
                    .resolve(id)
                    .ok_or(CompileError::UnknownAssumption { root, input, id })?;
                (premise.binding, Some(premise.reference))
            }
        };
        let slot = self
            .plan
            .bind(PlanInput {
                id: input,
                binding,
                assumption,
            })
            .map_err(|reason| CompileError::Invalid {
                root,
                assumption,
                reason,
            })?;
        if let Source::Column(column) = binding.source {
            if let Some((first, ty)) = self.columns.get(column) {
                if ty != binding.ty {
                    return Err(CompileError::ConflictingColumn {
                        column,
                        first,
                        second: input,
                    });
                }
            } else {
                self.columns.insert(column, (input, binding.ty));
            }
        }
        self.inputs.insert(input, slot);
        Ok(())
    }

    fn lower(&self, expression: Expression) -> Operation {
        let value = |operand| match operand {
            Operand::Input(id) => Value::Input(self.inputs.get(id).expect("input already bound")),
            Operand::Result(id) => Value::Result(
                self.results
                    .get(id)
                    .flatten()
                    .expect("dependency already emitted"),
            ),
        };
        match expression {
            Expression::Zero(quantity) => Operation::Zero(quantity),
            Expression::One => Operation::One,
            Expression::Floor(input) => Operation::Floor(value(input)),
            Expression::Binary { op, left, right } => Operation::Binary {
                op,
                left: value(left),
                right: value(right),
            },
            Expression::If {
                guard,
                when_true,
                when_false,
            } => Operation::Branch {
                guard: value(guard),
                when_true: value(when_true),
                when_false: value(when_false),
            },
            Expression::Custom { .. } => unreachable!("rejected before visiting operands"),
        }
    }
}

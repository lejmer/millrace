use millrace_assumption_ir::{Comparison, PredicateIr};
use millrace_assumption_resolver::{Applicability, ResolvedConstraint, ResolvedInput};
use millrace_core::RootId;
use millrace_dependency_analysis::{
    ConstraintDependencies, ExpressionDependencyGraph, collect_constraint_dependencies,
    collect_expression_dependencies,
};
use millrace_diagnostics::{CompileError, ConstraintError};
use millrace_expression_ir::OperandIr;
use millrace_model_ir::ModelIr;
use millrace_symbols::ValueType;

use crate::check::{SelectionTables, check_graph};

/// A typed premise is not evidence that the predicate holds. Only a
/// validated output selection can proceed to execution lowering.
pub struct TypedConstraintSelection<'a> {
    dependencies: ConstraintDependencies<'a>,
    tables: SelectionTables,
}

impl<'a> TypedConstraintSelection<'a> {
    pub fn dependencies(&self) -> &ExpressionDependencyGraph<'a> {
        self.dependencies.graph()
    }

    pub fn resolved_inputs(&self) -> &[ResolvedInput] {
        &self.tables.bindings
    }

    pub fn operand_type(&self, operand: OperandIr) -> Option<ValueType> {
        match operand {
            OperandIr::Expression(id) => {
                Some(self.tables.types[self.dependencies().expression_index(id)?])
            }
            OperandIr::Input(id) => Some(
                self.tables.bindings[self.dependencies().input_index(id)?]
                    .binding
                    .ty,
            ),
        }
    }

    pub fn constraints(&self) -> &[ResolvedConstraint<'a>] {
        self.dependencies.constraints()
    }

    /// Keep a symbolic guard unless an independent fixed binding decides it.
    pub fn applicability(&self, index: usize) -> Option<Applicability> {
        let constraint = self.constraints().get(index)?;
        Some(constraint.applicability(|id| {
            let slot = self
                .dependencies()
                .input_index(id)
                .expect("checked guard input");
            self.tables.bindings[slot].binding.source
        }))
    }
}

/// Check the selected outputs, their requirements and their research candidates
/// together. No premise is assumed true or used to validate another.
pub fn analyze_constraints<'a>(
    model: &'a ModelIr,
    roots: &[RootId],
) -> Result<TypedConstraintSelection<'a>, CompileError> {
    check_constraints(collect_expression_dependencies(model, roots)?, true)
}

fn check_constraints(
    graph: ExpressionDependencyGraph<'_>,
    include_candidates: bool,
) -> Result<TypedConstraintSelection<'_>, CompileError> {
    let dependencies = collect_constraint_dependencies(graph, include_candidates)?;
    let tables = check_graph(dependencies.graph())?;
    let selection = TypedConstraintSelection {
        dependencies,
        tables,
    };
    let ty = |operand| selection.operand_type(operand).expect("collected operand");
    for resolved in selection.constraints() {
        let fail = |reason| CompileError::Constraint {
            root: resolved.usage.root,
            reference: resolved.usage.reference,
            reason,
        };
        if let Some(guard) = resolved.declaration.guard
            && ty(guard) != ValueType::Boolean
        {
            return Err(fail(ConstraintError::InvalidGuard(guard, ty(guard))));
        }
        match resolved.declaration.predicate {
            PredicateIr::Holds(value) => {
                if ty(value) != ValueType::Boolean {
                    return Err(fail(ConstraintError::ExpectedBoolean(value, ty(value))));
                }
            }
            PredicateIr::Compare { left, op, right } => {
                let (left, right) = (ty(left), ty(right));
                if left != right || (left == ValueType::Boolean && op != Comparison::Equal) {
                    return Err(fail(ConstraintError::IncompatibleOperands { left, right }));
                }
            }
        }
    }
    Ok(selection)
}

/// Until enforcement is available, no active or conditional requirement
/// can disappear between semantic validation and execution lowering.
pub(super) fn check_requirements(
    graph: ExpressionDependencyGraph<'_>,
) -> Result<ExpressionDependencyGraph<'_>, CompileError> {
    let model = graph.model_ir();
    if !graph
        .roots()
        .iter()
        .any(|&(root, _)| model.constraints.required_for(root).next().is_some())
    {
        return Ok(graph);
    }
    let selection = check_constraints(graph, false)?;
    for (i, resolved) in selection.constraints().iter().enumerate() {
        if selection.applicability(i) != Some(Applicability::Inactive) {
            return Err(CompileError::Constraint {
                root: resolved.usage.root,
                reference: resolved.usage.reference,
                reason: ConstraintError::UnprovenRequirement,
            });
        }
    }
    // Discard all inactive dependencies, including otherwise unused columns.
    let roots: Vec<_> = selection
        .dependencies()
        .roots()
        .iter()
        .map(|&(root, _)| root)
        .collect();
    drop(selection);
    collect_expression_dependencies(model, &roots)
}

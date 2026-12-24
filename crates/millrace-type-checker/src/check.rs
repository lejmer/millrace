use millrace_assumption_resolver::{ResolvedInput, resolve_input};
use millrace_core::{ExpressionId, InlineIndex};
use millrace_dependency_analysis::ExpressionDependencyGraph;
use millrace_diagnostics::{BindingError, CompileError, SemanticError};
use millrace_expression_ir::{ExpressionIr, OperandIr};
use millrace_symbols::{BindingSource, InputAccess, QuantityType, Unit, ValueType};

use crate::binary::binary_result_type;

/// The selected roots, reachable definitions, resolved inputs and expression types
/// for one borrowed model snapshot. Only [`type_check_selection`] can construct it.
pub struct ValidatedModelSelection<'a> {
    graph: ExpressionDependencyGraph<'a>,
    tables: SelectionTables,
    requirements: Vec<millrace_assumption_solver::ResolvedRequirement<'a>>,
}

pub(super) struct SelectionTables {
    pub bindings: Vec<ResolvedInput>,
    pub types: Vec<ValueType>,
    check: Option<crate::ResolvedCheck>,
}

impl<'a> ValidatedModelSelection<'a> {
    #[inline]
    pub fn dependencies(&self) -> &ExpressionDependencyGraph<'a> {
        &self.graph
    }

    #[inline]
    pub fn resolved_inputs(&self) -> &[ResolvedInput] {
        &self.tables.bindings
    }

    #[inline]
    pub fn check(&self) -> Option<&crate::ResolvedCheck> {
        self.tables.check.as_ref()
    }

    pub fn requirements(&self) -> &[millrace_assumption_solver::ResolvedRequirement<'a>] {
        &self.requirements
    }

    pub fn expression_types(&self) -> &[ValueType] {
        &self.tables.types
    }

    /// Returns `None` for any definition outside this selection.
    pub fn expression_type(&self, id: ExpressionId) -> Option<ValueType> {
        self.graph
            .expression_index(id)
            .map(|pos| self.tables.types[pos])
    }
}

/// Resolve input bindings and check access, domains, units and operator signatures.
pub fn type_check_selection(
    graph: ExpressionDependencyGraph<'_>,
) -> Result<ValidatedModelSelection<'_>, CompileError> {
    if graph.model_ir().constraints.has_requirements() {
        return crate::constraint::check_requirements(graph);
    }
    certify(graph, Vec::new())
}

pub(super) fn certify<'a>(
    graph: ExpressionDependencyGraph<'a>,
    requirements: Vec<millrace_assumption_solver::ResolvedRequirement<'a>>,
) -> Result<ValidatedModelSelection<'a>, CompileError> {
    let tables = check_graph(&graph)?;
    Ok(certified_with_checks(graph, tables, requirements))
}

pub(super) fn certified_with_checks<'a>(
    graph: ExpressionDependencyGraph<'a>,
    tables: SelectionTables,
    requirements: Vec<millrace_assumption_solver::ResolvedRequirement<'a>>,
) -> ValidatedModelSelection<'a> {
    ValidatedModelSelection {
        graph,
        tables,
        requirements,
    }
}

pub(super) fn check_graph(
    graph: &ExpressionDependencyGraph<'_>,
) -> Result<SelectionTables, CompileError> {
    for node in graph.definitions() {
        if let ExpressionIr::Custom { id, version, .. } = *node.expression {
            return Err(CompileError::Unsupported {
                root: node.root,
                expression: node.id,
                id,
                version,
            });
        }
    }

    let mut columns = InlineIndex::default();
    let mut bindings = Vec::with_capacity(graph.first_input_uses().len());
    for read in graph.first_input_uses() {
        let input = resolve_input(graph.model_ir(), read.root, read.site, read.id)?;
        let invalid = |reason| CompileError::InvalidBinding {
            input: read.id,
            root: read.root,
            site: read.site,
            assumption: input.assumption,
            reason,
        };
        let binding = input.binding;
        if binding.access != InputAccess::Readable {
            return Err(invalid(BindingError::AccessDenied));
        }
        binding
            .validate()
            .map_err(|error| invalid(BindingError::InvalidValue(error)))?;
        if let BindingSource::Column(column) = binding.source {
            if let Some((first, ty)) = columns.get(column) {
                if ty != binding.ty {
                    return Err(CompileError::ConflictingColumn {
                        column,
                        first,
                        second: input.id,
                    });
                }
            } else {
                columns.insert(column, (input.id, binding.ty));
            }
        }
        bindings.push(input);
    }

    let check = crate::observation::resolve_check(graph, &bindings)?;
    let mut types = Vec::with_capacity(graph.definitions().len());
    for node in graph.definitions() {
        let lookup = |operand| match operand {
            OperandIr::Input(id) => {
                bindings[graph.input_index(id).expect("reachable input")]
                    .binding
                    .ty
            }
            OperandIr::Expression(id) => {
                types[graph.expression_index(id).expect("reachable definition")]
            }
        };
        let ty = infer_expression_type(*node.expression, lookup).map_err(|reason| {
            CompileError::Invalid {
                root: node.root,
                expression: node.id,
                reason,
            }
        })?;
        types.push(ty);
    }
    Ok(SelectionTables {
        bindings,
        check,
        types,
    })
}

fn infer_expression_type(
    expression: ExpressionIr,
    ty: impl Fn(OperandIr) -> ValueType,
) -> Result<ValueType, SemanticError> {
    match expression {
        ExpressionIr::Zero(quantity) => {
            if matches!(quantity.unit, Unit::SharesPerLot(_) | Unit::Price(_, _)) {
                return Err(SemanticError::InvalidZero(quantity));
            }
            Ok(quantity.into())
        }
        ExpressionIr::One => Ok(QuantityType::rational(Unit::Scalar).into()),
        ExpressionIr::Binary { op, left, right } => {
            let a = ty(left);
            let b = ty(right);
            binary_result_type(op, a, b).ok_or(SemanticError::TypeMismatch {
                op,
                left: (left, a),
                right: (right, b),
            })
        }
        ExpressionIr::Floor(value) => {
            let value_type = ty(value);
            let ValueType::Quantity(q) = value_type else {
                return Err(SemanticError::InvalidFloor(value_type));
            };
            Ok(QuantityType::integer(q.unit).into())
        }
        ExpressionIr::If {
            guard,
            when_true,
            when_false,
        } => {
            let condition = ty(guard);
            if condition != ValueType::Boolean {
                return Err(SemanticError::InvalidGuard(guard, condition));
            }
            let a = ty(when_true);
            let b = ty(when_false);
            if a != b {
                return Err(SemanticError::BranchTypes(a, b));
            }
            Ok(a)
        }
        ExpressionIr::Custom { .. } => unreachable!("checked before resolving operands"),
    }
}

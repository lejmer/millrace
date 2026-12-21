use millrace_assumption_resolver::{ResolvedInput, resolve};
use millrace_core::{ExpressionId, Index};
use millrace_dependency_analysis::Dependencies;
use millrace_diagnostics::{BindingError, CompileError, SemanticError};
use millrace_expression_ir::{Expression, Operand};
use millrace_symbols::{Access, QuantityType, Source, Unit, ValueType};

use crate::binary::result_type;

/// A certificate tied by borrowing to one semantic snapshot and root selection.
/// Only this pass can construct it. None of the facts are written to the model.
pub struct Validated<'a> {
    graph: Dependencies<'a>,
    bindings: Vec<ResolvedInput>,
    types: Vec<ValueType>,
}

impl<'a> Validated<'a> {
    #[inline]
    pub fn graph(&self) -> &Dependencies<'a> {
        &self.graph
    }

    #[inline]
    pub fn bindings(&self) -> &[ResolvedInput] {
        &self.bindings
    }

    #[inline]
    pub fn types(&self) -> &[ValueType] {
        &self.types
    }

    pub fn type_of(&self, id: ExpressionId) -> Option<ValueType> {
        self.graph.position(id).map(|pos| self.types[pos])
    }
}

pub fn check(graph: Dependencies<'_>) -> Result<Validated<'_>, CompileError> {
    for node in graph.definitions() {
        if let Expression::Custom { id, version, .. } = *node.expression {
            return Err(CompileError::Unsupported {
                root: node.root,
                expression: node.id,
                id,
                version,
            });
        }
    }

    let mut columns = Index::default();
    let mut bindings = Vec::with_capacity(graph.reads().len());
    for read in graph.reads() {
        let input = resolve(graph.model(), read.root, read.expression, read.id)?;
        let invalid = |reason| CompileError::InvalidBinding {
            input: read.id,
            root: read.root,
            expression: read.expression,
            assumption: input.assumption,
            reason,
        };
        let binding = input.binding;
        if binding.access != Access::Readable {
            return Err(invalid(BindingError::AccessDenied));
        }
        binding
            .validate()
            .map_err(|error| invalid(BindingError::InvalidValue(error)))?;
        if let Source::Column(column) = binding.source {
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

    let mut types = Vec::with_capacity(graph.definitions().len());
    for node in graph.definitions() {
        let lookup = |operand| match operand {
            Operand::Input(id) => {
                bindings[graph.input_index(id).expect("reachable input")]
                    .binding
                    .ty
            }
            Operand::Expression(id) => types[graph.position(id).expect("reachable definition")],
        };
        let ty = infer(*node.expression, lookup).map_err(|reason| CompileError::Invalid {
            root: node.root,
            expression: node.id,

            reason,
        })?;
        types.push(ty);
    }
    Ok(Validated {
        graph,
        bindings,
        types,
    })
}

fn infer(
    expression: Expression,
    ty: impl Fn(Operand) -> ValueType,
) -> Result<ValueType, SemanticError> {
    match expression {
        Expression::Zero(quantity) => {
            if matches!(quantity.unit, Unit::SharesPerLot(_) | Unit::Price(_, _)) {
                return Err(SemanticError::InvalidZero(quantity));
            }
            Ok(quantity.into())
        }
        Expression::One => Ok(QuantityType::rational(Unit::Scalar).into()),
        Expression::Binary { op, left, right } => {
            let a = ty(left);
            let b = ty(right);
            result_type(op, a, b).ok_or(SemanticError::TypeMismatch {
                op,
                left: (left, a),
                right: (right, b),
            })
        }
        Expression::Floor(value) => {
            let value_type = ty(value);
            let ValueType::Quantity(q) = value_type else {
                return Err(SemanticError::InvalidFloor(value_type));
            };
            Ok(QuantityType::integer(q.unit).into())
        }
        Expression::If {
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
        Expression::Custom { .. } => unreachable!("checked before resolving operands"),
    }
}

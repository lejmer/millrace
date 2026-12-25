//! Discharge selected text and builder conditions as one set. Recover
//! comparisons only from the validated Boolean graph, never from spelling.
use crate::check::check_graph;
use millrace_assumption_ir::{
    ConstraintIr, ConstraintRole, ConstraintUseIr, PredicateIr as Predicate,
};
use millrace_assumption_resolver::ResolvedConstraint;
use millrace_assumption_solver::{RequirementResolution, solve_selected};
use millrace_core::{AssumptionId, InputId, RootId};
use millrace_dependency_analysis::collect_expression_dependencies;
use millrace_diagnostics::{
    CompileError, ConstraintError, Diagnostic, DiagnosticCode as Code, Issue, IssueKind as E,
};
use millrace_expression_ir::{
    BinaryOperator as Op, Comparison as C, ExpressionIr as Expr, OperandIr as Arg,
};
use millrace_model_ir::{BoundModel, Condition, InputIr, ModelIr};
use millrace_source::SourceSpan;
use millrace_symbols::{AssumptionRef, BindingSource, ScalarValue, ValueType};

fn literal(ir: &ModelIr, v: Arg) -> Option<bool> {
    let Arg::Input(id) = v else { return None };
    let InputIr::Direct(binding) = ir.inputs.get(&id)? else {
        return None;
    };
    if let BindingSource::Fixed(ScalarValue::Boolean(b)) = binding.source {
        Some(b)
    } else {
        None
    }
}
fn expression(ir: &ModelIr, v: Arg) -> Option<Expr> {
    let Arg::Expression(id) = v else { return None };
    ir.expressions.get(&id).copied()
}
fn comparison(ir: &ModelIr, v: Arg) -> Option<Predicate> {
    if let Some(Expr::Binary {
        op: Op::Greater,
        left,
        right,
    }) = expression(ir, v)
    {
        return Some(Predicate::Compare {
            left,
            op: C::Greater,
            right,
        });
    }
    let Expr::If {
        guard,
        when_true,
        when_false,
    } = expression(ir, v)?
    else {
        return None;
    };
    if literal(ir, when_true) == Some(false)
        && literal(ir, when_false) == Some(true)
        && let Some(Expr::Binary {
            op: Op::Greater,
            left,
            right,
        }) = expression(ir, guard)
    {
        return Some(Predicate::Compare {
            left,
            op: C::AtMost,
            right,
        });
    }
    None
}
fn constraint(ir: &ModelIr, id: RootId) -> ConstraintIr {
    let v = Arg::Expression(ir.roots[&id]);
    if let Some(predicate) = comparison(ir, v) {
        return ConstraintIr {
            guard: None,
            predicate,
        };
    }
    // A false guard selects true. Preserve it separately for applicability.
    let (guard, x) = match expression(ir, v) {
        Some(Expr::If {
            guard,
            when_true,
            when_false,
        }) if literal(ir, when_false) == Some(true) => (Some(guard), when_true),
        _ => (None, v),
    };
    let predicate = if let Some(pred) = comparison(ir, x) {
        pred
    } else if let Some(Expr::If {
        guard: a,
        when_true: b,
        when_false: c,
    }) = expression(ir, x)
        && literal(ir, c) == Some(false)
        && let Some(Predicate::Compare {
            left,
            op: C::AtMost,
            right,
        }) = comparison(ir, a)
        && comparison(ir, b)
            == Some(Predicate::Compare {
                left: right,
                op: C::AtMost,
                right: left,
            })
    {
        Predicate::Compare {
            left,
            op: C::Equal,
            right,
        }
    } else {
        Predicate::Holds(x)
    };
    ConstraintIr { guard, predicate }
}

pub fn discharge(
    model: &BoundModel,
    tests: &[&Condition],
    outputs: &[RootId],
    site: SourceSpan,
    fixed: impl Fn(InputId) -> Option<ScalarValue>,
) -> Result<Vec<RequirementResolution>, Issue> {
    let roots: Vec<_> = tests
        .iter()
        .map(|t| t.test)
        .chain(outputs.iter().copied())
        .collect();
    let at = |root| {
        tests
            .iter()
            .find(|c| c.test == root)
            .map_or(site, |c| c.span)
    };
    let diagnose = |error: CompileError| {
        let code = E::Existing(error.code());
        match error {
            CompileError::Constraint {
                root,
                reason: ConstraintError::Conflict { other_root, .. },
                ..
            } => Issue::new(at(root), code, "").with_related(at(other_root)),
            CompileError::UndefinedOutput {
                root, expression, ..
            }
            | CompileError::Constraint {
                root,
                reason: ConstraintError::Undefined { expression, .. },
                ..
            } => Issue::new(
                model.origins.get(&expression).copied().unwrap_or(at(root)),
                code,
                "",
            ),
            CompileError::Constraint { root, .. } => Issue::new(at(root), code, ""),
            _ => Issue::new(site, code, error.to_string()),
        }
    };
    let graph = collect_expression_dependencies(&model.ir, &roots).map_err(diagnose)?;
    let mut tables = check_graph(&graph).map_err(diagnose)?;
    for item in &mut tables.bindings {
        if matches!(item.binding.source, BindingSource::Column(_))
            && let Some(v) = fixed(item.id)
        {
            item.binding.source = BindingSource::Fixed(v);
            item.binding.validate().map_err(|_| {
                Issue::new(
                    model.port_sites.get(&item.id).copied().unwrap_or(site),
                    E::Existing(Code::InvalidInput),
                    "",
                )
            })?;
        }
    }
    let mut declarations = Vec::with_capacity(tests.len());
    for c in tests {
        let id = model.ir.roots[&c.test];
        if tables.types[graph.expression_index(id).unwrap()] != ValueType::Boolean {
            return Err(Issue::new(c.span, E::Existing(Code::InvalidConstraint), ""));
        }
        declarations.push(constraint(&model.ir, c.test));
    }
    let uses: Vec<_> = tests
        .iter()
        .zip(&declarations)
        .map(|(c, declaration)| ResolvedConstraint {
            usage: ConstraintUseIr {
                root: c.test,
                reference: AssumptionRef {
                    id: AssumptionId(c.test.0),
                    revision: c.span.source().revision,
                },
                role: if c.fixed {
                    ConstraintRole::RequiredStatic
                } else {
                    ConstraintRole::Required
                },
            },
            declaration,
        })
        .collect();
    Ok(solve_selected(&graph, &tables.bindings, &uses, outputs)
        .map_err(diagnose)?
        .into_iter()
        .map(|r| r.resolution)
        .collect())
}

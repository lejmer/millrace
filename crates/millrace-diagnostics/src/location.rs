use crate::{CompileError, ConstraintError, Diagnostic, InputSite, SourceSpan};
use millrace_core::{ExpressionId, InputId, RootId};
use millrace_symbols::AssumptionRef;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum DiagnosticSite {
    Output(RootId),
    Input(InputId),
    Expression(ExpressionId),
    Constraint(RootId, AssumptionRef),
    Intervention(RootId, AssumptionRef),
    Query(RootId),
    Premise(AssumptionRef),
}

/// A side table per authored snapshot. No source bytes or offsets in
/// semantic nodes, execution plans, scratch or replay manifests.
#[derive(Default)]
pub struct SourceMap(Vec<(DiagnosticSite, SourceSpan)>);

impl SourceMap {
    /// Consume the frontend's table in place. Ambiguous use sites cannot
    /// be resolved by declaration order.
    pub fn new(mut entries: Vec<(DiagnosticSite, SourceSpan)>) -> Result<Self, DiagnosticSite> {
        entries.sort_unstable_by_key(|(site, _)| *site);
        if let Some(pair) = entries.windows(2).find(|p| p[0].0 == p[1].0) {
            return Err(pair[0].0);
        }
        Ok(Self(entries))
    }

    pub fn span(&self, site: DiagnosticSite) -> Option<SourceSpan> {
        let index = self.0.binary_search_by_key(&site, |(key, _)| *key).ok()?;
        Some(self.0[index].1)
    }

    pub fn locate(&self, diagnostic: &impl Diagnostic) -> [Option<SourceSpan>; 2] {
        diagnostic
            .sites()
            .map(|site| site.and_then(|key| self.span(key)))
    }
}

pub(super) fn compile_sites(error: CompileError) -> [Option<DiagnosticSite>; 2] {
    use DiagnosticSite::{Constraint, Expression, Input, Output, Premise};
    let (main, related) = match error {
        CompileError::Constraint {
            root,
            reference,
            reason,
        } => (
            Constraint(root, reference),
            Some(match reason {
                ConstraintError::Conflict {
                    other_root, other, ..
                } => Constraint(other_root, other),
                ConstraintError::Undefined { expression, .. } => Expression(expression),
                _ => Premise(reference),
            }),
        ),
        CompileError::UndefinedOutput {
            root, expression, ..
        }
        | CompileError::Invalid {
            root, expression, ..
        }
        | CompileError::Unsupported {
            root, expression, ..
        }
        | CompileError::UnknownExpression { root, expression } => {
            (Expression(expression), Some(Output(root)))
        }
        CompileError::InvalidBinding {
            root, site, input, ..
        }
        | CompileError::UnboundInput { root, site, input }
        | CompileError::InvalidPremise {
            root, site, input, ..
        } => (
            match site {
                InputSite::Constraint(r) => Constraint(root, r),
                InputSite::Expression(e) => Expression(e),
            },
            Some(Input(input)),
        ),
        CompileError::Observation { root, .. }
        | CompileError::UnknownRoot(root)
        | CompileError::DuplicateOutput(root) => (Output(root), None),
        CompileError::Cycle(e) => (Expression(e), None),
        CompileError::ConflictingColumn { first, second, .. } => {
            (Input(second), Some(Input(first)))
        }
        CompileError::EmptyOutputs => return [None, None],
    };
    [Some(main), related]
}

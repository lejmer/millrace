use millrace_core::{ExpressionId, InlineIndex, InputId, RootId};
use millrace_diagnostics::CompileError;
use millrace_expression_ir::{ExpressionIr, OperandIr};
use millrace_model_ir::ModelIr;

#[derive(Clone, Copy, Debug)]
pub struct ExpressionDefinition<'a> {
    pub id: ExpressionId,
    pub expression: &'a ExpressionIr,
    /// First selected use, for deterministic diagnostics.
    pub root: RootId,
}

#[derive(Clone, Copy, Debug)]
pub struct FirstInputUse {
    pub id: InputId,
    pub expression: ExpressionId,
    pub root: RootId,
}

/// A topological view of the selected roots, borrowing exactly one model.
/// The expression operands retain every edge, including repeated uses.
pub struct ExpressionDependencyGraph<'a> {
    model: &'a ModelIr,
    nodes: Vec<ExpressionDefinition<'a>>,
    reads: Vec<FirstInputUse>,
    roots: Vec<(RootId, ExpressionId)>,
    // None marks an open definition on the active dependency path.
    positions: InlineIndex<ExpressionId, Option<usize>>,
    inputs: InlineIndex<InputId, usize>,
}

impl<'a> ExpressionDependencyGraph<'a> {
    #[inline]
    pub fn model_ir(&self) -> &'a ModelIr {
        self.model
    }

    #[inline]
    pub fn definitions(&self) -> &[ExpressionDefinition<'a>] {
        &self.nodes
    }

    #[inline]
    pub fn first_input_uses(&self) -> &[FirstInputUse] {
        &self.reads
    }

    #[inline]
    pub fn roots(&self) -> &[(RootId, ExpressionId)] {
        &self.roots
    }

    #[inline]
    pub fn expression_index(&self, id: ExpressionId) -> Option<usize> {
        self.positions.get(id).flatten()
    }

    #[inline]
    pub fn input_index(&self, id: InputId) -> Option<usize> {
        self.inputs.get(id)
    }
}

enum TraversalTask<'a> {
    Visit(ExpressionId),
    Read(ExpressionId, InputId),
    Finish(ExpressionDefinition<'a>),
}

/// Walk the selected outputs in order and reject missing definitions or cycles.
pub fn collect_expression_dependencies<'a>(
    model: &'a ModelIr,
    roots: &[RootId],
) -> Result<ExpressionDependencyGraph<'a>, CompileError> {
    if roots.is_empty() {
        return Err(CompileError::EmptyOutputs);
    }
    // Bound initial reservations for sparse queries over large models.
    const INITIAL: usize = 32;
    let mut graph = ExpressionDependencyGraph {
        model,
        nodes: Vec::with_capacity(model.expressions.len().min(INITIAL)),
        reads: Vec::with_capacity(model.inputs.len().min(INITIAL)),
        roots: Vec::with_capacity(roots.len()),
        positions: InlineIndex::default(),
        inputs: InlineIndex::default(),
    };
    let mut outputs = InlineIndex::default();
    let mut work = Vec::new();
    for &root in roots {
        if outputs.get(root).is_some() {
            return Err(CompileError::DuplicateOutput(root));
        }
        outputs.insert(root, ());
        let &id = model
            .roots
            .get(&root)
            .ok_or(CompileError::UnknownRoot(root))?;
        graph.roots.push((root, id));
        work.push(TraversalTask::Visit(id));
        while let Some(task) = work.pop() {
            match task {
                TraversalTask::Visit(id) => {
                    match graph.positions.get(id) {
                        Some(Some(_)) => continue,
                        Some(None) => return Err(CompileError::Cycle(id)),
                        None => {}
                    }
                    let expression =
                        model
                            .expressions
                            .get(&id)
                            .ok_or(CompileError::UnknownExpression {
                                root,
                                expression: id,
                            })?;
                    graph.positions.insert(id, None);
                    work.push(TraversalTask::Finish(ExpressionDefinition {
                        id,
                        root,
                        expression,
                    }));
                    for operand in expression.operands().rev() {
                        work.push(match operand {
                            OperandIr::Input(input) => TraversalTask::Read(id, input),
                            OperandIr::Expression(child) => TraversalTask::Visit(child),
                        });
                    }
                }
                TraversalTask::Read(expression, id) => {
                    if graph.inputs.get(id).is_none() {
                        graph.inputs.insert(id, graph.reads.len());
                        graph.reads.push(FirstInputUse {
                            root,
                            expression,
                            id,
                        });
                    }
                }
                TraversalTask::Finish(node) => {
                    graph.positions.insert(node.id, Some(graph.nodes.len()));
                    graph.nodes.push(node);
                }
            }
        }
    }
    Ok(graph)
}

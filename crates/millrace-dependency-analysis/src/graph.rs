use millrace_core::{ExpressionId, Index, InputId, RootId};
use millrace_diagnostics::CompileError;
use millrace_expression_ir::{Expression, Operand};
use millrace_model_ir::ModelIr;

#[derive(Clone, Copy, Debug)]
pub struct Definition<'a> {
    pub id: ExpressionId,
    pub expression: &'a Expression,
    /// First selected use, for deterministic diagnostics.
    pub root: RootId,
}

#[derive(Clone, Copy, Debug)]
pub struct InputUse {
    pub id: InputId,
    pub expression: ExpressionId,
    pub root: RootId,
}

/// A topological view of the selected roots, borrowing exactly one model.
/// The expression operands retain every edge, including repeated uses.
pub struct Dependencies<'a> {
    model: &'a ModelIr,
    nodes: Vec<Definition<'a>>,
    reads: Vec<InputUse>,
    roots: Vec<(RootId, ExpressionId)>,
    // None marks an open definition on the active dependency path.
    positions: Index<ExpressionId, Option<usize>>,
    inputs: Index<InputId, usize>,
}

impl<'a> Dependencies<'a> {
    #[inline]
    pub fn model(&self) -> &'a ModelIr {
        self.model
    }

    #[inline]
    pub fn definitions(&self) -> &[Definition<'a>] {
        &self.nodes
    }

    #[inline]
    pub fn reads(&self) -> &[InputUse] {
        &self.reads
    }

    #[inline]
    pub fn roots(&self) -> &[(RootId, ExpressionId)] {
        &self.roots
    }

    #[inline]
    pub fn position(&self, id: ExpressionId) -> Option<usize> {
        self.positions.get(id).flatten()
    }

    #[inline]
    pub fn input_index(&self, id: InputId) -> Option<usize> {
        self.inputs.get(id)
    }
}

enum Task<'a> {
    Visit(ExpressionId),
    Read(ExpressionId, InputId),
    Finish(Definition<'a>),
}

pub fn dependencies<'a>(
    model: &'a ModelIr,
    roots: &[RootId],
) -> Result<Dependencies<'a>, CompileError> {
    if roots.is_empty() {
        return Err(CompileError::EmptyOutputs);
    }
    // Bound initial reservations for sparse queries over large models.
    const INITIAL: usize = 32;
    let mut graph = Dependencies {
        model,
        nodes: Vec::with_capacity(model.expressions.len().min(INITIAL)),
        reads: Vec::with_capacity(model.inputs.len().min(INITIAL)),
        roots: Vec::with_capacity(roots.len()),
        positions: Index::default(),
        inputs: Index::default(),
    };
    let mut outputs = Index::default();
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
        work.push(Task::Visit(id));
        while let Some(task) = work.pop() {
            match task {
                Task::Visit(id) => {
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
                    work.push(Task::Finish(Definition {
                        id,
                        root,
                        expression,
                    }));
                    for operand in expression.operands().rev() {
                        work.push(match operand {
                            Operand::Input(input) => Task::Read(id, input),
                            Operand::Expression(child) => Task::Visit(child),
                        });
                    }
                }
                Task::Read(expression, id) => {
                    if graph.inputs.get(id).is_none() {
                        graph.inputs.insert(id, graph.reads.len());
                        graph.reads.push(InputUse {
                            root,
                            expression,
                            id,
                        });
                    }
                }
                Task::Finish(node) => {
                    graph.positions.insert(node.id, Some(graph.nodes.len()));
                    graph.nodes.push(node);
                }
            }
        }
    }
    Ok(graph)
}

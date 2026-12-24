use millrace_assumption_resolver::{ResolvedConstraint, resolve_constraint};
use millrace_core::{ExpressionId, InlineIndex, InputId, RootId};
use millrace_diagnostics::{CompileError, InputSite};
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
    pub site: InputSite,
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
        graph.visit(root, id, &mut work)?;
    }
    Ok(graph)
}

impl<'a> ExpressionDependencyGraph<'a> {
    fn visit_constraint(
        &mut self,
        resolved: ResolvedConstraint<'a>,
        work: &mut Vec<TraversalTask<'a>>,
    ) -> Result<(), CompileError> {
        let usage = resolved.usage;
        let root = usage.root;
        for operand in resolved.declaration.operands() {
            match operand {
                OperandIr::Expression(id) => self.visit(root, id, work)?,
                OperandIr::Input(id) => {
                    self.record_read(root, InputSite::Constraint(usage.reference), id)
                }
            }
        }
        Ok(())
    }

    fn record_read(&mut self, root: RootId, site: InputSite, id: InputId) {
        if self.inputs.get(id).is_none() {
            self.inputs.insert(id, self.reads.len());
            self.reads.push(FirstInputUse { root, site, id });
        }
    }

    fn visit(
        &mut self,
        root: RootId,
        id: ExpressionId,
        work: &mut Vec<TraversalTask<'a>>,
    ) -> Result<(), CompileError> {
        work.push(TraversalTask::Visit(id));
        while let Some(task) = work.pop() {
            match task {
                TraversalTask::Visit(id) => {
                    match self.positions.get(id) {
                        Some(Some(_)) => continue,
                        Some(None) => return Err(CompileError::Cycle(id)),
                        None => {}
                    }
                    let expression =
                        self.model
                            .expressions
                            .get(&id)
                            .ok_or(CompileError::UnknownExpression {
                                root,
                                expression: id,
                            })?;
                    self.positions.insert(id, None);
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
                    self.record_read(root, InputSite::Expression(expression), id);
                }
                TraversalTask::Finish(node) => {
                    self.positions.insert(node.id, Some(self.nodes.len()));
                    self.nodes.push(node);
                }
            }
        }

        Ok(())
    }
}

/// Additional dependencies are part of the analysis only. The extended
/// graph cannot be consumed as an ordinary output selection for lowering.
pub struct ConstraintDependencies<'a> {
    graph: ExpressionDependencyGraph<'a>,
    constraints: Vec<ResolvedConstraint<'a>>,
}

impl<'a> ConstraintDependencies<'a> {
    pub fn into_graph(self) -> ExpressionDependencyGraph<'a> {
        self.graph
    }

    pub fn graph(&self) -> &ExpressionDependencyGraph<'a> {
        &self.graph
    }

    pub fn constraints(&self) -> &[ResolvedConstraint<'a>] {
        &self.constraints
    }
}

pub fn collect_constraint_dependencies<'a>(
    mut graph: ExpressionDependencyGraph<'a>,
    include_candidates: bool,
) -> Result<ConstraintDependencies<'a>, CompileError> {
    let model = graph.model;
    let mut work = Vec::new();
    let mut constraints = Vec::new();
    for index in 0..graph.roots.len() {
        let root = graph.roots[index].0;
        let required = model.constraints.required_for(root);
        let candidates = include_candidates
            .then(|| model.constraints.candidates_for(root))
            .into_iter()
            .flatten();
        for usage in required.chain(candidates) {
            let resolved = resolve_constraint(model, usage)?;
            graph.visit_constraint(resolved, &mut work)?;
            constraints.push(resolved);
        }
    }
    Ok(ConstraintDependencies { graph, constraints })
}

/// Rebuild the smaller executable graph only when static checks removed
/// dependencies. Keep output order and first-use diagnostics unchanged.
pub fn collect_deferred_dependencies<'a>(
    mut graph: ExpressionDependencyGraph<'a>,
    checks: impl Iterator<Item = ResolvedConstraint<'a>>,
    retained_reads: impl Iterator<Item = FirstInputUse>,
) -> Result<ExpressionDependencyGraph<'a>, CompileError> {
    let mut work = Vec::new();
    for resolved in checks {
        graph.visit_constraint(resolved, &mut work)?;
    }
    for read in retained_reads {
        graph.record_read(read.root, read.site, read.id);
    }
    Ok(graph)
}

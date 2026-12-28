//! Resolve operation declarations in the mapping's lexical module.
use super::*;
use millrace_symbols::Inputs;
use millrace_type_checker::routine::interpretation::{Handler, Interpretation, OperationKey as Key};

pub(super) struct Rules {
    pub(super) mapping: Interpretation,
    pub(super) site: SourceSpan,
}

pub(crate) fn validate<'a>(index: &'a Index, module: &str, decl: Node<'a>) -> Checked<()> {
    let id = Symbol::local(module, name(decl)?);

    resolve(&mut World::new(index, 0), &id, decl).map(|_| ())
}

pub(super) fn resolve<'a>(world: &mut World<'a>, symbol: &Symbol, n: Node<'a>) -> Checked<Rules> {
    let module = &symbol.module;

    let decl = world
        .types
        .index
        .node(symbol)
        .filter(|d| d.kind() == K::Mapping)
        .ok_or_else(|| issue(n, E::TypeMismatch))?;

    let mut types = decl.parts().filter(|p| p.kind() == K::Type);

    let mut next = || {
        world
            .types
            .resolve(module, types.next().ok_or_else(|| issue(n, E::TypeMismatch))?, &Map::new())
    };

    let source = next()?;
    let target = next()?;

    if source == target {
        return Err(issue(decl, E::TypeMismatch));
    }

    let mut handlers: Vec<Handler> = vec![];

    for row in decl.parts().filter(|p| p.kind() == K::OperationMap) {
        let key = row.parts().next().unwrap();
        let mut paths = row.parts().filter(|p| p.kind() == K::Path).collect::<Vec<_>>().into_iter();
        let path = paths.next_back().ok_or_else(|| issue(row, E::Missing))?;

        let handler = world
            .types
            .index
            .resolve(module, &crate::index::path(path))
            .ok_or_else(|| issue(path, E::Unknown))?;

        if !world
            .types
            .index
            .node(&handler)
            .is_some_and(|n| matches!(n.kind(), K::Function | K::Predicate))
        {
            return Err(issue(path, E::InvalidCall));
        }

        let entry = world.instance(handler, vec![], path)?;
        let signature = world.entries[entry].signature.clone();

        let T::Callable(params, out) = &signature else {
            return Err(issue(path, E::InvalidCall));
        };

        let op = if let Some(source_path) = paths.next() {
            let label = crate::index::path(source_path);

            if label != "constant"
                && let Some(function) = world.types.index.resolve(module, &label)
            {
                let id = world.instance(function, vec![], source_path)?;

                if marker(row, Token::Sample) {
                    if !world.samplers.contains_key(&id) {
                        return Err(issue(row, E::InvalidCall));
                    }

                    Key::Sample(id)
                } else {
                    // Replacing a checked body would discard its original
                    // contract. Such helpers must be interpreted recursively.
                    if world.entries[id]
                        .source
                        .parts()
                        .any(|part| matches!(part.kind(), K::Contract | K::Guard))
                    {
                        return Err(issue(source_path, E::InvalidCall));
                    }

                    Key::Function(id)
                }
            } else if marker(row, Token::Sample) {
                return Err(issue(row, E::InvalidCall));
            } else if label == "constant" {
                if params.len() != 1 || params[0].1 != source || **out != target {
                    return Err(issue(row, E::TypeMismatch));
                }

                Key::Constant
            } else {
                Key::Primitive(match label.as_str() {
                    "sqrt" => B::Sqrt,
                    "exp" => B::Exp,
                    "ln" => B::Ln,
                    "cos" => B::Cos,
                    "sin" => B::Sin,
                    "erfc" => B::Erfc,
                    "min" => B::Min,
                    "max" => B::Max,
                    "dot" => B::Dot,
                    "outer" => B::Outer,
                    "conj" => B::Conj,
                    "adjoint" => B::Adjoint,
                    "floor" => B::Floor,
                    "to_real" => B::ToReal,
                    "cartesian" => B::Cartesian,
                    "real_part" => B::RealPart,
                    "imag_part" => B::ImagPart,
                    "inverse" => B::Inverse,
                    "rank" => B::Rank,
                    "matrix_power" => B::MatrixPower,
                    "rows" => B::Rows,
                    "cols" => B::Cols,
                    "length" => B::Length,
                    _ => return Err(issue(key, E::Unknown)),
                })
            }
        } else {
            Key::Primitive(match key.token_kind() {
                Some(Token::Minus) if params.len() == 1 => B::Neg,
                Some(Token::Minus) => B::Sub,
                Some(Token::Plus) => B::Add,
                Some(Token::Star) => B::Mul,
                Some(Token::Slash) => B::Div,
                Some(Token::At) => B::Contract,
                Some(Token::Solve) => B::Solve,
                Some(Token::Power) => B::Pow,
                Some(Token::Not) => B::Not,
                Some(Token::Transpose) => B::Transpose,
                Some(Token::Equal) => B::Eq,
                Some(Token::NotEqual) => B::Ne,
                Some(Token::Less) => B::Lt,
                Some(Token::Greater) => B::Gt,
                Some(Token::LessEqual) => B::Le,
                Some(Token::GreaterEqual) => B::Ge,
                _ => return Err(issue(key, E::Unknown)),
            })
        };

        if let Key::Primitive(b) = op
            && b.arity() != params.len()
        {
            return Err(issue(row, E::InvalidCall));
        }

        if handlers
            .iter()
            .any(|h| h.operation == op && h.accepts(params.iter().map(|p| &p.1), out))
        {
            return Err(issue(row, E::Duplicate));
        }

        handlers.push(Handler { operation: op, entry, signature });
    }

    Ok(Rules {
        mapping: Interpretation { source, target, handlers },
        site: n.significant_span(),
    })
}

impl Rules {
    pub(super) fn ty(&self, t: &T) -> T {
        self.mapping.ty(t)
    }

    pub(super) fn parameters(&self, ps: &Inputs) -> Inputs {
        self.mapping.parameters(ps)
    }

    pub(super) fn specialize(
        &self,
        ir: &mut Routines,
        base: usize,
        src: usize,
        dst: usize,
        coordinates: &Map<usize, usize>,
    ) -> Checked<()> {
        self.mapping
            .specialize(ir, base, src, dst, coordinates)
            .map_err(|at| Issue::new(at, E::MissingInterpretation).with_related(self.site))
    }
}

//! T4. Match available static evidence before contextualising literal arguments.
//! The selected instance still goes through ordinary argument and result checking.
use super::call::order;
use super::{
    Builder, Checked, D, E, K, Node, Parameters, Symbol, T, Token, Types, issue, marker, name, params, type_node,
};
use crate::index::path;
use millrace_symbols::{Axis, Basis, Measure};

fn generics(n: Node<'_>) -> impl Iterator<Item = Node<'_>> {
    n.child(K::GenericList)
        .into_iter()
        .flat_map(|list| list.parts())
        .filter(|g| g.kind() == K::Generic)
}

struct Inference<'a> {
    decl: Node<'a>,
    bindings: Parameters,
    quantities: Vec<(Node<'a>, Measure)>,
}

impl<'a> Inference<'a> {
    fn offer(&mut self, pattern: Node<'a>, actual: &T) -> Checked<()> {
        let actual = match actual {
            T::Nullable(inner) if marker(pattern, Token::Question) => inner.as_ref(),
            t => t,
        };

        if matches!(actual, T::Axis(Axis::Dynamic)) {
            return Ok(());
        }

        if let Some(inner) = pattern.child(K::Type) {
            match actual {
                T::Sequence(t) => self.offer(inner, t)?,
                T::Tuple(types) => {
                    for (p, t) in pattern.parts().filter(|n| n.kind() == K::Type).zip(types.iter()) {
                        self.offer(p, t)?;
                    }
                }
                T::Model(args, result) => {
                    for p in params(pattern) {
                        let key = name(p)?;

                        if let Some((_, t, _)) = args.iter().find(|p| &*p.0 == key) {
                            self.offer(type_node(p)?, t)?;
                        }
                    }

                    self.offer(inner, result)?;
                }
                T::Callable(args, result) => {
                    for (p, (_, t, _)) in params(pattern).zip(args.iter()) {
                        self.offer(type_node(p)?, t)?;
                    }

                    self.offer(inner, result)?;
                }
                _ => {}
            }

            return Ok(());
        }

        let Some(p) = pattern.child(K::Path) else {
            return Ok(());
        };

        let key = path(p);

        if generics(self.decl).any(|g| name(g).ok() == Some(&key)) {
            let value = match actual {
                T::View(schema) if marker(pattern, Token::View) => T::Schema(schema.clone()),
                T::Number(d, _) if pattern.child(K::UnitProduct).is_some() => T::number(*d),
                _ => actual.clone(),
            };

            if let Some(before) = self.bindings.insert(key.clone(), value.clone())
                && before != value
            {
                return Err(issue(pattern, E::TypeMismatch));
            }
        }

        if let T::Number(_, u) = actual
            && (!u.0.is_empty() || pattern.child(K::UnitProduct).is_some())
        {
            self.quantities.push((pattern, u.clone()));
        }

        let Some(list) = pattern.child(K::TypeArguments) else {
            return Ok(());
        };

        let mut args = list
            .parts()
            .filter(|n| matches!(n.kind(), K::Type | K::Integer) || n.token_kind() == Some(Token::Question));

        let mut next = |value: &T| -> Checked<()> {
            if let Some(n) = args.next().filter(|n| n.kind() == K::Type) {
                self.offer(n, value)?;
            }

            Ok(())
        };

        match actual {
            T::Number(D::ExactComplex, _) if key == "complex" => next(&T::number(D::Rational))?,
            T::Number(D::Complex, _) if key == "complex" => next(&T::number(D::Real))?,
            T::Vector(t, a, _) => {
                next(t)?;
                next(&T::Axis(a.clone()))?;
            }
            T::Matrix(t, a, b) => {
                next(t)?;
                next(&T::Axis(a.clone()))?;
                next(&T::Axis(b.clone()))?;
            }
            T::View(schema) if key == "dataset" => next(&schema.payload)?,
            T::View(schema) | T::Schema(schema) => {
                for t in schema.arguments.iter() {
                    next(t)?;
                }
            }
            T::Point(point) => {
                for t in point.arguments.iter() {
                    next(t)?;
                }
            }
            T::Nominal(_, ts) => {
                for t in ts.iter() {
                    next(t)?;
                }
            }
            _ => {}
        }

        Ok(())
    }

    /// Normalise a quantity with one symbolic unit at a time. Temporary
    /// types stay outside the instance cache used to compile actual code.
    fn units(&mut self, types: &Types<'a>, module: &str) -> Checked<()> {
        if self.quantities.is_empty() {
            return Ok(());
        }

        let mut scratch = Types::new(types.index);

        loop {
            let previous = self.bindings.len();

            for g in generics(self.decl) {
                let key = name(g)?;

                let Some(bound) = g.child(K::Path) else {
                    continue;
                };

                if self.bindings.contains_key(key)
                    || marker(g, Token::Const)
                    || matches!(
                        path(bound).as_str(),
                        "ordered_scalar" | "scalar" | "complex" | "qty" | "space" | "dataset"
                    )
                {
                    continue;
                }

                let unrestricted = path(bound) == "unit";

                let dimension = if unrestricted {
                    "<unit expression>".into()
                } else if let Some(dim) = types.index.resolve(module, &path(bound)) {
                    dim.qualified().into()
                } else {
                    continue;
                };

                let unknown = Basis {
                    identity: "<unit parameter>".into(),
                    dimension,
                    scale: 0,
                };

                let mut trial = self.bindings.clone();

                trial.insert(key.into(), T::Unit(unknown.clone()));

                for (pattern, actual) in &self.quantities {
                    let Ok(T::Number(_, formal)) = scratch.resolve(module, *pattern, &trial) else {
                        continue;
                    };

                    if unrestricted {
                        if let Some(u) = millrace_type_checker::infer_measure(&formal, actual, &unknown) {
                            self.bindings.insert(key.into(), T::unit_expression(u));
                            break;
                        }
                    } else if let Some(unit) = millrace_type_checker::infer_unit(&formal, actual, &unknown) {
                        self.bindings.insert(key.into(), T::Unit(unit));
                        break;
                    }
                }
            }

            if self.bindings.len() == previous {
                return Ok(());
            }
        }
    }

    fn finish(mut self, types: &mut Types<'a>, module: &str) -> Checked<Vec<T>> {
        for parameter in generics(self.decl) {
            if let Some(component) = parameter.child(K::TypeArguments).and_then(|list| list.child(K::Type)) {
                if let Some(T::Schema(schema)) = self.bindings.get(name(parameter)?).cloned() {
                    self.offer(component, &schema.payload)?;
                    continue;
                }

                if let Some(T::Point(point)) = self.bindings.get(name(parameter)?).cloned() {
                    self.offer(component, &point.displacement)?;
                    continue;
                }

                let domain = match self.bindings.get(name(parameter)?).and_then(T::domain) {
                    Some(D::Complex) => D::Real,
                    Some(D::ExactComplex) => D::Rational,
                    _ => continue,
                };

                self.offer(component, &T::number(domain))?;
            }
        }

        self.units(types, module)?;

        let mut out = vec![];

        for g in generics(self.decl) {
            let key = name(g)?;

            let t = if let Some(v) = self.bindings.get(key) {
                v.clone()
            } else {
                let default = type_node(g)?;
                let value = types.resolve(module, default, &self.bindings)?;

                self.bindings.insert(key.into(), value.clone());

                value
            };

            out.push(t);
        }

        Ok(out)
    }
}

impl<'a> Builder<'_, 'a> {
    /// A sum of typed vectors in the same space preserves the full
    /// element and space identity. Never speculate about literal operands.
    fn argument_evidence(&mut self, n: Node<'a>) -> Option<T> {
        // The declared result of a direct, monomorphic call is already
        // known. Do not execute it or infer a nested generic call twice.
        if n.kind() == K::Postfix
            && n.parts().nth(1).is_some_and(|p| p.kind() == K::Arguments)
            && n.parts().nth(2).is_none()
        {
            let head = n.parts().next()?;

            if self.projection_scope(head.text()) {
                return None;
            }

            let T::Callable(_, result) = self.head_type(n, head)? else {
                return None;
            };

            return Some((*result).clone());
        }

        if n.kind() != K::Sum {
            return self.static_type(n);
        }

        let mut terms = n.parts().filter(|x| !x.kind().token());
        let first = self.static_type(terms.next()?)?;

        if !matches!(first, T::Vector(..) | T::Matrix(..)) {
            return None;
        }

        terms.all(|t| self.static_type(t).as_ref() == Some(&first)).then_some(first)
    }

    pub(super) fn infer(
        &mut self,
        symbol: &Symbol,
        decl: Node<'a>,
        args: Option<Node<'a>>,
        want: Option<&T>,
        sampled: bool,
    ) -> Checked<Vec<T>> {
        let mut evidence = Inference {
            decl,
            bindings: Parameters::new(),
            quantities: vec![],
        };

        let callable = matches!(decl.kind(), K::Function | K::Predicate | K::Method);
        let mut inputs = vec![];

        if callable {
            for p in params(decl) {
                let key = name(p)?;

                if sampled
                    && decl.child(K::Uses).is_some_and(|clause| {
                        clause.parts().any(|binding| {
                            binding.kind() == K::Innovation && binding.name().is_some_and(|id| id.text() == key)
                        })
                    })
                {
                    continue;
                }

                inputs.push((key, marker(p, Token::Pos), type_node(p)?));
            }
        } else if let Some(t) = decl.child(K::Type) {
            inputs.push(("value", true, t));
        } else {
            for p in decl.parts().filter(|p| p.kind() == K::Field) {
                inputs.push((name(p)?, false, type_node(p)?));
            }
        }

        let mut fallback = vec![];

        if let Some(list) = args {
            let labels = inputs.iter().map(|&(key, pos, _)| (key, pos)).collect::<Vec<_>>();

            for (i, e) in order(list, &labels)? {
                let pattern = inputs[i].2;

                if let Some(actual) = self.argument_evidence(e) {
                    evidence.offer(pattern, &actual)?;
                } else if let Some(t) = literal_type(e) {
                    fallback.push((pattern, t));
                }
            }
        }

        if let Some(expected) = want {
            if callable {
                let result = if args.is_none()
                    && let T::Callable(ps, t) = expected
                {
                    for ((_, _, p), (_, actual, _)) in inputs.iter().zip(ps.iter()) {
                        evidence.offer(*p, actual)?;
                    }

                    t.as_ref()
                } else {
                    expected
                };

                if decl.kind() == K::Function {
                    let output = type_node(decl)?;

                    // Erasing a named schema at the use site cannot replace an
                    // already inferred dataset parameter inside the callee.
                    let erased = matches!(result, T::View(s) if s.identity.is_none())
                        && marker(output, Token::View)
                        && output
                            .child(K::Path)
                            .is_some_and(|p| matches!(evidence.bindings.get(&path(p)), Some(T::Schema(_))));

                    if !erased {
                        evidence.offer(output, result)?;
                    }
                }
            } else if let T::Nominal(key, ts) = expected
                && **key == symbol.qualified()
            {
                for (g, t) in generics(decl).zip(ts.iter()) {
                    let key = name(g)?;

                    if let Some(before) = evidence.bindings.insert(key.into(), t.clone())
                        && before != *t
                    {
                        return Err(issue(g, E::TypeMismatch));
                    }
                }
            } else if decl.kind() == K::Quantity {
                evidence.offer(type_node(decl)?, expected)?;
            }
        }

        // A decimal peer takes precedence over an integer literal.
        fallback.sort_by_key(|(_, t)| t.domain() == Some(D::Int));

        for (pattern, t) in fallback {
            if let Some(p) = pattern.child(K::Path)
                && !evidence.bindings.contains_key(&path(p))
            {
                evidence.offer(pattern, &t)?;
            }
        }

        evidence.finish(&mut self.world.types, &symbol.module)
    }
}

fn literal_type(n: Node<'_>) -> Option<T> {
    let mut tokens = n
        .significant()
        .filter(|t| !matches!(t.token_kind(), Some(Token::Minus | Token::LeftParen | Token::RightParen)));

    let t = tokens.next()?;

    if tokens.next().is_some() {
        return None;
    }

    match t.token_kind()? {
        Token::True | Token::False => Some(T::Bool),
        _ if t.kind() == K::Integer => Some(T::number(D::Int)),
        _ if t.kind() == K::Decimal => Some(T::number(D::Rational)),
        _ => None,
    }
}

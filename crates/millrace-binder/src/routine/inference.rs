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
        if matches!(actual, T::Axis(Axis::Dynamic)) {
            return Ok(());
        }

        if let Some(inner) = pattern.child(K::Type) {
            match actual {
                T::Sequence(t) => self.offer(inner, t)?,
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
                T::Number(d, _) if pattern.child(K::UnitProduct).is_some() => T::number(*d),
                _ => actual.clone(),
            };

            if let Some(before) = self.bindings.insert(key, value.clone())
                && before != value
            {
                return Err(issue(pattern, E::TypeMismatch));
            }
        }

        if let T::Number(_, u) = actual
            && !u.0.is_empty()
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
            T::Vector(t, a, _) => {
                next(t)?;
                next(&T::Axis(a.clone()))?;
            }
            T::Matrix(t, a, b) => {
                next(t)?;
                next(&T::Axis(a.clone()))?;
                next(&T::Axis(b.clone()))?;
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

                if self.bindings.contains_key(key) || marker(g, Token::Const) || path(bound) == "numeric" {
                    continue;
                }

                let Some(dim) = types.index.resolve(module, &path(bound)) else {
                    continue;
                };

                let unknown = Basis {
                    identity: "<unit parameter>".into(),
                    dimension: dim.qualified().into(),
                    scale: 0,
                };

                let mut trial = self.bindings.clone();

                trial.insert(key.into(), T::Unit(unknown.clone()));

                for (pattern, actual) in &self.quantities {
                    let Ok(T::Number(_, formal)) = scratch.resolve(module, *pattern, &trial) else {
                        continue;
                    };

                    if let Some(unit) = millrace_type_checker::infer_unit(&formal, actual, &unknown) {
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

        let callable = matches!(decl.kind(), K::Function | K::Predicate);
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

                if let Some(actual) = self.static_type(e) {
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
                    evidence.offer(type_node(decl)?, result)?;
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

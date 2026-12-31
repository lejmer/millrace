use crate::Index;
use crate::index::{issue, path};
use millrace_diagnostics::{Issue, IssueKind as E};
use millrace_symbols::known::names;
use millrace_symbols::{Axis, Basis, CoordinateSpace, Domain as D, Measure, Type as T, UnitPower};
use millrace_symbols::{Parameters, Symbol, TypeInstances};
use millrace_syntax::{Kind as K, SyntaxNode as Node, TokenKind as Token};
use std::collections::{BTreeMap as Map, BTreeSet};
use std::sync::Arc;

type Checked<T> = Result<T, Issue>;

fn unit_power(factor: Node<'_>) -> Option<UnitPower> {
    let mut parts = factor.parts();

    if !parts.any(|part| part.token_kind() == Some(Token::Power)) {
        return Some(UnitPower::ONE);
    }

    let mut parts = parts.peekable();
    let fraction = parts.next_if(|p| p.token_kind() == Some(Token::LeftParen)).is_some();
    let negative = parts.next_if(|p| p.token_kind() == Some(Token::Minus)).is_some();
    let numerator = power_integer(parts.next()?, negative)?;

    if !fraction {
        return Some(numerator.into());
    }

    let denominator = power_integer(parts.nth(1)?, false)?;

    UnitPower::new(numerator, denominator).ok()
}

fn power_integer(token: Node<'_>, negative: bool) -> Option<i64> {
    if !token.token_kind()?.is_integer() {
        return None;
    }

    // Accumulate negatively so the minimum signed numerator is representable.
    let value = token
        .text()
        .bytes()
        .filter(|&b| b != b'_')
        .try_fold(0i64, |v, b| v.checked_mul(10)?.checked_sub(i64::from(b - b'0')))?;

    if negative {
        Some(value)
    } else {
        value.checked_neg()
    }
}

pub struct Types<'a> {
    pub index: &'a Index,
    instances: TypeInstances,
    active: BTreeSet<Symbol>,
}

impl<'a> Types<'a> {
    pub fn new(index: &'a Index) -> Self {
        Self {
            index,
            instances: Map::new(),
            active: BTreeSet::new(),
        }
    }

    pub fn count(&self) -> usize {
        self.instances.len()
    }

    pub fn args(&mut self, m: &str, n: Node<'_>, env: &Parameters) -> Checked<Vec<T>> {
        let mut args = vec![];

        if let Some(list) = n.child(K::TypeArguments) {
            for a in list.parts() {
                match a.kind() {
                    K::Type => args.push(self.resolve_context(m, a, env, true)?),
                    K::UnitProduct => args.push(T::unit_expression(self.units(m, a, env)?)),
                    K::Integer => args.push(T::Axis(Axis::Size(
                        a.text().replace('_', "").parse().map_err(|_| issue(a, E::Domain))?,
                    ))),
                    _ if a.token_kind() == Some(Token::Question) => args.push(T::Axis(Axis::Dynamic)),
                    _ => {}
                }
            }
        }

        Ok(args)
    }

    pub fn resolve(&mut self, m: &str, n: Node<'_>, env: &Parameters) -> Checked<T> {
        self.resolve_context(m, n, env, false)
    }

    fn resolve_context(&mut self, m: &str, n: Node<'_>, env: &Parameters, argument: bool) -> Checked<T> {
        millrace_base::on_stack(|| self.inner(m, n, env)).and_then(|ty| {
            if matches!(ty, T::Schema(_)) && !argument {
                return Err(issue(n, E::TypeMismatch));
            }

            if !n.parts().any(|part| part.token_kind() == Some(Token::Question)) {
                return Ok(ty);
            }

            if matches!(
                ty,
                T::Nullable(_) | T::Schema(_) | T::Unit(_) | T::Axis(_) | T::UnitExpression(_) | T::Pattern(_)
            ) {
                return Err(issue(n, E::TypeMismatch));
            }

            Ok(T::Nullable(ty.into()))
        })
    }

    fn inner(&mut self, m: &str, n: Node<'_>, env: &Parameters) -> Checked<T> {
        if let Some(inner) = n.child(K::Type) {
            let t = self.resolve(m, inner, env)?;

            if n.parts().next().is_some_and(|p| p.token_kind() == Some(Token::LeftParen)) {
                let items = n
                    .parts()
                    .filter(|p| p.kind() == K::Type)
                    .map(|p| self.resolve(m, p, env))
                    .collect::<Checked<Vec<_>>>()?;

                return Ok(T::Tuple(items.into()));
            }

            if let Some(list) = n.child(K::Parameters) {
                let mut params: Vec<(std::sync::Arc<str>, T, bool)> = vec![];

                for param in list.parts().filter(|x| x.kind() == K::Parameter) {
                    let name = param.name().ok_or_else(|| issue(param, E::Missing))?;

                    params.push((
                        name.text().into(),
                        self.resolve(m, param.child(K::Type).ok_or_else(|| issue(param, E::Missing))?, env)?,
                        param.parts().any(|k| k.token_kind() == Some(Token::Pos)),
                    ))
                }

                if n.parts().any(|p| p.token_kind() == Some(Token::Model)) {
                    params.sort_by(|a, b| a.0.cmp(&b.0));

                    if params.iter().any(|p| p.2) || params.windows(2).any(|p| p[0].0 == p[1].0) {
                        return Err(issue(n, E::InvalidCall));
                    }

                    return Ok(T::Model(params.into(), t.into()));
                }

                return Ok(T::Callable(params.into(), t.into()));
            }

            return Ok(T::Sequence(t.into()));
        }

        let p = n.child(K::Path).ok_or_else(|| issue(n, E::Missing))?;
        let name = path(p);

        if n.parts().any(|t| t.token_kind() == Some(Token::View)) {
            let args = self.args(m, n, env)?;

            if name == "dataset" {
                let [payload] = args.as_slice() else {
                    return Err(issue(n, E::InvalidCall));
                };

                if matches!(
                    payload,
                    T::Schema(_) | T::View(_) | T::Unit(_) | T::Axis(_) | T::UnitExpression(_) | T::Pattern(_)
                ) {
                    return Err(issue(n, E::TypeMismatch));
                }

                return Ok(T::View(millrace_symbols::Schema::structural(payload.clone()).into()));
            }

            let subject = if let Some(t) = env.get(&name) {
                if !args.is_empty() {
                    return Err(issue(n, E::InvalidCall));
                }

                t.clone()
            } else {
                let symbol = self.index.resolve(m, &name).ok_or_else(|| issue(p, E::Unknown))?;

                self.instantiate(&symbol, args, n)?
            };

            let T::Schema(schema) = subject else {
                return Err(issue(n, E::TypeMismatch));
            };

            return Ok(T::View(schema));
        }

        if name == names::VECTOR
            && let Some(list) = n.child(K::TypeArguments)
        {
            let parts: Vec<_> = list
                .parts()
                .filter(|t| {
                    matches!(t.kind(), K::Type | K::Integer)
                        || t.token_kind() == Some(millrace_syntax::TokenKind::Question)
                })
                .collect();

            if !(2..=3).contains(&parts.len()) || parts.len() == 3 && path(parts[2]) != "row" {
                return Err(issue(n, E::TypeMismatch));
            }

            let axis = match parts[1].kind() {
                K::Integer => Axis::Size(parts[1].text().replace('_', "").parse().map_err(|_| issue(n, E::Domain))?),
                K::Type => {
                    let T::Axis(a) = self.resolve(m, parts[1], env)? else {
                        return Err(issue(parts[1], E::TypeMismatch));
                    };

                    a
                }
                _ => Axis::Dynamic,
            };

            let t = if let Some(labels) = axis.labels()
                && parts[0].descendants().any(|c| c.kind() == K::Path && path(c) == path(parts[1]))
            {
                let mut types = vec![];
                let mut local = env.clone();

                for basis in labels.iter() {
                    local.insert(path(parts[1]), T::Unit(basis.clone()));

                    types.push(self.resolve(m, parts[0], &local)?)
                }

                if types.iter().any(|t| t.domain() != types[0].domain()) {
                    return Err(issue(n, E::TypeMismatch));
                }

                T::Pattern(types.into())
            } else {
                self.resolve(m, parts[0], env)?
            };

            if !matches!(t, T::Number(..) | T::Pattern(_)) {
                return Err(issue(n, E::TypeMismatch));
            }

            return Ok(T::Vector(t.into(), axis, parts.len() == 3));
        }

        let args = self.args(m, n, env)?;

        let ty = match (name.as_str(), args.as_slice()) {
            (names::INT, []) => T::number(D::Int),
            (names::RATIONAL, []) => T::number(D::Rational),
            (names::BOOL, []) => T::Bool,
            (names::REAL, []) => T::number(D::Real),
            (names::COMPLEX, []) => T::number(D::Complex),
            (names::COMPLEX, [T::Number(d, u)]) if u.0.is_empty() && matches!(d, D::Rational | D::Real) => {
                T::number(if *d == D::Rational {
                    D::ExactComplex
                } else {
                    D::Complex
                })
            }
            (names::MATRIX, [t @ T::Number(..), T::Axis(a), T::Axis(b)]) => {
                T::Matrix(t.clone().into(), a.clone(), b.clone())
            }
            (x, []) if env.contains_key(x) => env[x].clone(),
            _ => {
                let sym = self.index.resolve(m, &name).ok_or_else(|| issue(p, E::Unknown))?;

                self.instantiate(&sym, args, n)?
            }
        };

        if let Some(units) = n.child(K::UnitProduct) {
            if let T::Number(d, u) = ty
                && u.0.is_empty()
            {
                return Ok(T::Number(d, self.units(m, units, env)?));
            }

            return Err(issue(n, E::TypeMismatch));
        }

        Ok(ty)
    }

    fn units(&mut self, m: &str, n: Node<'_>, env: &Parameters) -> Checked<Measure> {
        let mut out = Measure::default();
        let mut divide = false;

        for f in n.parts() {
            match f.token_kind() {
                Some(Token::Star) => {
                    divide = false;
                    continue;
                }
                Some(Token::Slash) => {
                    divide = true;
                    continue;
                }
                _ => {}
            }

            let base = if let Some(inner) = f.child(K::UnitProduct) {
                self.units(m, inner, env)?
            } else if f.child(K::Path).is_some() {
                match self.resolve(m, f, env)? {
                    T::Unit(b) => Measure::basis(b),
                    T::UnitExpression(measure) => measure,
                    _ => return Err(issue(f, E::TypeMismatch)),
                }
            } else {
                Measure::default()
            };

            let exponent = unit_power(f).ok_or_else(|| issue(f, E::InvalidUnitPower))?;

            out = if divide {
                out.quotient(&base, exponent)
            } else {
                out.product(&base, exponent)
            }
            .ok_or_else(|| issue(f, E::InvalidUnitPower))?;
        }

        Ok(out)
    }

    pub fn parameters(&mut self, m: &str, n: Node<'_>, args: &mut Vec<T>) -> Checked<Parameters> {
        let mut env = Map::new();

        for (i, p) in n
            .child(K::GenericList)
            .into_iter()
            .flat_map(|x| x.parts())
            .filter(|x| x.kind() == K::Generic)
            .enumerate()
        {
            let key = p.name().ok_or_else(|| issue(p, E::Missing))?.text();

            if args.len() == i {
                let default = p.child(K::Type).ok_or_else(|| issue(p, E::Missing))?;

                args.push(self.resolve(m, default, &env)?)
            }

            let t = &args[i];

            if let Some(bound) = p.child(K::Path) {
                let ok = match path(bound).as_str() {
                    "dataset" => {
                        let T::Schema(schema) = t else {
                            return Err(issue(p, E::TypeMismatch));
                        };

                        self.args(m, p, &env)?.as_slice() == std::slice::from_ref(&schema.payload)
                    }
                    "point" => {
                        let T::Point(point) = t else {
                            return Err(issue(p, E::TypeMismatch));
                        };

                        p.child(K::TypeArguments).is_none()
                            || self.args(m, p, &env)?.as_slice() == std::slice::from_ref(&point.displacement)
                    }
                    "unit" => matches!(t, T::Unit(_) | T::UnitExpression(_)),
                    "space" => matches!(t, T::Axis(Axis::Space(_))),
                    "scalar" => matches!(t,T::Number(_,u) if u.0.is_empty()),
                    names::COMPLEX => {
                        let component = match t {
                            T::Number(D::Complex, u) if u.0.is_empty() => D::Real,
                            T::Number(D::ExactComplex, u) if u.0.is_empty() => D::Rational,
                            _ => return Err(issue(p, E::TypeMismatch)),
                        };

                        p.child(K::TypeArguments).is_none() || self.args(m, p, &env)? == [T::number(component)]
                    }
                    "qty" => matches!(t, T::Number(..)),
                    "ordered_scalar" => {
                        matches!(t, T::Number(D::Int | D::Rational | D::Real, u) if u.0.is_empty())
                    }
                    names::INT if p.parts().any(|x| x.token_kind() == Some(Token::Const)) => {
                        matches!(t, T::Axis(Axis::Size(_)))
                    }
                    _ => {
                        let dimension = self
                            .index
                            .resolve(m, &path(bound))
                            .ok_or_else(|| issue(bound, E::Unknown))?
                            .qualified();

                        match t {
                            T::Unit(b) => *b.dimension == dimension,
                            T::Axis(a) => a.labels().is_some_and(|list| list.iter().all(|b| *b.dimension == dimension)),
                            _ => false,
                        }
                    }
                };

                if !ok {
                    return Err(issue(p, E::TypeMismatch));
                }
            } else if matches!(t, T::Schema(_) | T::Unit(_) | T::UnitExpression(_) | T::Axis(_) | T::Pattern(_)) {
                return Err(issue(p, E::TypeMismatch));
            }

            if env.insert(key.to_string(), t.clone()).is_some() {
                return Err(issue(p, E::Duplicate));
            }
        }

        if args.len() != env.len() {
            return Err(issue(n, E::InvalidCall));
        }

        Ok(env)
    }

    pub fn instantiate(&mut self, id: &Symbol, args: Vec<T>, origin: Node<'_>) -> Checked<T> {
        // Resolve arguments before entering this declaration. A return to
        // its body (even with growing substitutions) is a real cycle.
        if !self.active.insert(id.clone()) {
            return Err(issue(origin, E::Cycle));
        }

        let result = self.instantiate_body(id, args, origin);

        self.active.remove(id);

        result
    }

    fn instantiate_body(&mut self, id: &Symbol, mut args: Vec<T>, origin: Node<'_>) -> Checked<T> {
        let n = self.index.node(id).ok_or_else(|| issue(origin, E::Unknown))?;
        let m = &id.module;
        let env = self.parameters(m, n, &mut args)?;
        let key = (id.clone(), args);

        if let Some(t) = self.instances.get(&key) {
            return Ok(t.clone());
        }

        let result = match n.kind() {
            K::Dataset => {
                let row = n.child(K::Type).ok_or_else(|| issue(n, E::Missing))?;
                let payload = self.resolve(m, row, &env)?;

                T::Schema(Arc::new(millrace_symbols::Schema {
                    identity: Some(id.qualified().into()),
                    arguments: key.1.clone().into(),
                    payload,
                }))
            }
            K::Alias | K::Quantity => {
                let t = self.resolve(m, n.child(K::Type).ok_or_else(|| issue(n, E::Missing))?, &env)?;

                if n.kind() == K::Quantity && !matches!(t, T::Number(..)) {
                    return Err(issue(n, E::TypeMismatch));
                }

                t
            }
            K::Enum => {
                let mut variants = Map::new();
                let owner: Arc<str> = id.qualified().into();

                for field in n.parts().filter(|v| v.kind() == K::Variant) {
                    let name = field.name().ok_or_else(|| issue(field, E::Missing))?.text();
                    let code = u32::try_from(variants.len()).map_err(|_| issue(field, E::ResourceLimit))?;

                    let label: Arc<str> = name.into();
                    let member = millrace_symbols::Variant { owner: owner.clone(), label: label.clone(), code };

                    if variants.insert(label, Arc::new(member)).is_some() {
                        return Err(issue(field, E::Duplicate));
                    }
                }

                T::Enum(Arc::new(millrace_symbols::Enumeration {
                    identity: id.qualified().into(),
                    variants,
                }))
            }
            K::Point => {
                let displacement = self.resolve(m, n.child(K::Type).ok_or_else(|| issue(n, E::Missing))?, &env)?;

                if !displacement.displacement() {
                    return Err(issue(n, E::TypeMismatch));
                }

                T::Point(Arc::new(millrace_symbols::AffinePoint {
                    identity: id.qualified().into(),
                    arguments: key.1.clone().into(),
                    displacement,
                }))
            }
            K::CoordinateSpace => {
                let identity = id.qualified().into();

                let space = if let Some(token) = n.child(K::Integer) {
                    let size = token
                        .text()
                        .replace('_', "")
                        .parse::<usize>()
                        .ok()
                        .filter(|&n| n > 0 && n <= i64::MAX as usize)
                        .ok_or_else(|| issue(token, E::Domain))?;

                    CoordinateSpace::Extent(identity, size)
                } else {
                    let mut unique = BTreeSet::new();
                    let mut labels = vec![];

                    for a in n.parts().filter(|n| n.kind() == K::Type) {
                        let T::Unit(u) = self.resolve(m, a, &env)? else {
                            return Err(issue(a, E::TypeMismatch));
                        };

                        if !unique.insert(u.clone()) {
                            return Err(issue(a, E::Duplicate));
                        }

                        if labels.first().is_some_and(|prev: &Basis| prev.dimension != u.dimension) {
                            return Err(issue(a, E::TypeMismatch));
                        }

                        labels.push(u)
                    }

                    CoordinateSpace::Labelled(identity, labels.into())
                };

                T::Axis(Axis::Space(Arc::new(space)))
            }
            K::Unit => {
                let dim = n.child(K::Path).ok_or_else(|| issue(n, E::Missing))?;
                let symbol = self.index.resolve(m, &path(dim)).ok_or_else(|| issue(dim, E::Unknown))?;

                if self.index.node(&symbol).is_none_or(|d| d.kind() != K::Dimension) {
                    return Err(issue(dim, E::TypeMismatch));
                }

                let scale = match n.child(K::Integer) {
                    Some(i) => i
                        .text()
                        .replace('_', "")
                        .parse::<u8>()
                        .ok()
                        .filter(|s| *s <= 18)
                        .ok_or_else(|| issue(i, E::Domain))?,
                    None => 0,
                };

                let mut identity = id.qualified();

                if !key.1.is_empty() {
                    identity.push('<');
                    identity.push_str(&key.1.iter().map(T::label).collect::<Vec<_>>().join(","));

                    identity.push('>')
                }

                T::Unit(Basis {
                    dimension: symbol.qualified().into(),
                    identity: identity.into(),
                    scale,
                })
            }
            K::Nominal | K::Opaque | K::Event => T::Nominal(Arc::from(id.qualified()), key.1.clone().into()),
            _ => return Err(issue(origin, E::TypeMismatch)),
        };

        if let Some(collection) = millrace_symbols::known::collection(&result) {
            self.check_key(collection.key, origin, &mut BTreeSet::new(), &mut Vec::new())?;
        }

        self.instances.insert(key, result.clone());

        Ok(result)
    }
}

impl Types<'_> {
    fn check_key(&mut self, ty: &T, at: Node<'_>, done: &mut BTreeSet<T>, path: &mut Vec<T>) -> Checked<()> {
        if done.contains(ty) {
            return Ok(());
        }

        match ty {
            T::Bool | T::Number(..) | T::Enum(_) => {}
            T::Nullable(inner) | T::Vector(inner, ..) | T::Matrix(inner, ..) | T::Sequence(inner) => {
                millrace_base::on_stack(|| self.check_key(inner, at, done, path))?;
            }
            T::Point(p) => millrace_base::on_stack(|| self.check_key(&p.displacement, at, done, path))?,
            T::Nominal(name, args)
                if millrace_symbols::known::collection(ty).is_none()
                    && millrace_symbols::known::iteration(ty).is_none() =>
            {
                enter_record(path, ty, at)?;

                let (module, label) = name.rsplit_once('.').ok_or_else(|| issue(at, E::Unknown))?;

                let symbol = Symbol::local(module, label);

                let node = self
                    .index
                    .node(&symbol)
                    .filter(|n| matches!(n.kind(), K::Nominal | K::Event))
                    .ok_or_else(|| issue(at, E::TypeMismatch))?;

                let env = self.parameters(module, node, &mut args.to_vec())?;

                for field in node.parts().filter(|n| matches!(n.kind(), K::Field | K::Type)) {
                    let t = field.child(K::Type).filter(|_| field.kind() == K::Field).unwrap_or(field);
                    let member = self.resolve(module, t, &env)?;

                    millrace_base::on_stack(|| self.check_key(&member, at, done, path)).map_err(|e| {
                        if path.len() == 1 {
                            e.with_related(field.significant_span())
                        } else {
                            e
                        }
                    })?;
                }

                path.pop();
                done.insert(ty.clone());
            }
            _ => return Err(issue(at, E::TypeMismatch)),
        }

        Ok(())
    }
}

/// A nested wrapper such as Box<Box<int>> consumes an argument. An
/// expansion that returns to the declaration without descending into
/// an argument would require an infinite inline representation.
pub(crate) fn enter_record(path: &mut Vec<T>, ty: &T, site: Node<'_>) -> Checked<()> {
    let T::Nominal(name, _) = ty else {
        unreachable!()
    };

    if let Some(T::Nominal(_, args)) = path.iter().rev().find(|t| matches!(t, T::Nominal(n, _) if n == name)) {
        let mut pending = args.iter().collect::<Vec<_>>();

        loop {
            match pending.pop() {
                None => return Err(issue(site, E::Cycle)),
                Some(t) if t == ty => break,
                Some(T::Nominal(_, args) | T::Tuple(args)) => pending.extend(args.iter()),
                Some(T::Nullable(inner) | T::Sequence(inner) | T::Vector(inner, ..) | T::Matrix(inner, ..)) => {
                    pending.push(inner)
                }
                _ => {}
            }
        }
    }

    path.push(ty.clone());

    Ok(())
}

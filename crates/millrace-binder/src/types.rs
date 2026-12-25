use crate::Index;
use crate::index::{issue, path};
use millrace_diagnostics::{Issue, IssueKind as E};
use millrace_symbols::{Axis, Basis, Domain as D, Measure, Type as T};
use millrace_symbols::{Parameters, Symbol, TypeInstances};
use millrace_syntax::{Kind as K, SyntaxNode as Node, TokenKind as Token};
use std::collections::{BTreeMap as Map, BTreeSet};
use std::sync::Arc;
type Checked<T> = Result<T, Issue>;
pub struct Types<'a> {
    pub index: &'a Index,
    instances: TypeInstances,
    depth: usize,
}
impl<'a> Types<'a> {
    pub fn new(index: &'a Index) -> Self {
        Self {
            index,
            instances: Map::new(),
            depth: 0,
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
                    K::Type => args.push(self.resolve(m, a, env)?),
                    K::Integer => args.push(T::Axis(Axis::Size(
                        a.text()
                            .replace('_', "")
                            .parse()
                            .map_err(|_| issue(a, E::Domain))?,
                    ))),
                    _ if a.token_kind() == Some(Token::Question) => {
                        args.push(T::Axis(Axis::Dynamic))
                    }
                    _ => {}
                }
            }
        }
        Ok(args)
    }
    pub fn resolve(&mut self, m: &str, n: Node<'_>, env: &Parameters) -> Checked<T> {
        if self.depth >= 64 {
            return Err(issue(n, E::Cycle));
        }
        self.depth += 1;
        let r = self.inner(m, n, env);
        self.depth -= 1;
        r
    }
    fn inner(&mut self, m: &str, n: Node<'_>, env: &Parameters) -> Checked<T> {
        if let Some(inner) = n.child(K::Type) {
            let t = self.resolve(m, inner, env)?;
            if let Some(list) = n.child(K::Parameters) {
                let mut params = vec![];
                for param in list.parts().filter(|x| x.kind() == K::Parameter) {
                    let name = param.name().ok_or_else(|| issue(param, E::Missing))?;
                    params.push((
                        name.text().into(),
                        self.resolve(
                            m,
                            param
                                .child(K::Type)
                                .ok_or_else(|| issue(param, E::Missing))?,
                            env,
                        )?,
                        param.parts().any(|k| k.token_kind() == Some(Token::Pos)),
                    ))
                }
                return Ok(T::Callable(params.into(), t.into()));
            }
            return Ok(T::Sequence(t.into()));
        }
        let p = n.child(K::Path).ok_or_else(|| issue(n, E::Missing))?;
        let name = path(p);
        if name == "vector"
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
                K::Integer => Axis::Size(
                    parts[1]
                        .text()
                        .replace('_', "")
                        .parse()
                        .map_err(|_| issue(n, E::Domain))?,
                ),
                K::Type => {
                    let T::Axis(a) = self.resolve(m, parts[1], env)? else {
                        return Err(issue(parts[1], E::TypeMismatch));
                    };
                    a
                }
                _ => Axis::Dynamic,
            };
            let t = if let Axis::Labels(labels) = &axis
                && parts[0]
                    .descendants()
                    .any(|c| c.kind() == K::Path && path(c) == path(parts[1]))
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
            ("int", []) => T::number(D::Int),
            ("rational", []) => T::number(D::Rational),
            ("bool", []) => T::Bool,
            ("real", []) => T::number(D::Real),
            ("complex", []) => T::number(D::Complex),
            ("complex", [T::Number(d, u)])
                if u.0.is_empty() && matches!(d, D::Rational | D::Real) =>
            {
                T::number(if *d == D::Rational {
                    D::ExactComplex
                } else {
                    D::Complex
                })
            }

            ("matrix", [t @ T::Number(..), T::Axis(a), T::Axis(b)]) => {
                T::Matrix(t.clone().into(), a.clone(), b.clone())
            }
            (x, []) if env.contains_key(x) => env[x].clone(),
            _ => {
                let sym = self
                    .index
                    .resolve(m, &name)
                    .ok_or_else(|| issue(p, E::Unknown))?;
                self.instantiate(&sym, args, n)?
            }
        };
        if let Some(units) = n.child(K::UnitProduct) {
            if let T::Number(d, u) = ty
                && u.0.is_empty()
                && !matches!(d, D::Complex | D::ExactComplex)
            {
                return Ok(T::Number(d, self.units(m, units, env)?));
            }
            return Err(issue(n, E::TypeMismatch));
        }
        Ok(ty)
    }
    fn units(&mut self, m: &str, n: Node<'_>, env: &Parameters) -> Checked<Measure> {
        let mut out = Measure::default();
        let mut sign = 1i64;
        for f in n.parts() {
            match f.token_kind() {
                Some(Token::Star) => {
                    sign = 1;
                    continue;
                }
                Some(Token::Slash) => {
                    sign = -1;
                    continue;
                }
                _ => {}
            }
            let base = if let Some(inner) = f.child(K::UnitProduct) {
                self.units(m, inner, env)?
            } else if f.child(K::Path).is_some() {
                let T::Unit(b) = self.resolve(m, f, env)? else {
                    return Err(issue(f, E::TypeMismatch));
                };
                Measure::basis(b)
            } else {
                Measure::default()
            };
            let exponent = if f.parts().any(|x| x.token_kind() == Some(Token::Power)) {
                let raw = f
                    .parts()
                    .skip_while(|x| x.token_kind() != Some(Token::Power))
                    .skip(1)
                    .map(|x| x.text())
                    .collect::<String>()
                    .replace('_', "");
                raw.parse::<i64>().map_err(|_| issue(f, E::Domain))?
            } else {
                1
            };
            out = out
                .product(
                    &base,
                    exponent
                        .checked_mul(sign)
                        .ok_or_else(|| issue(f, E::Domain))?,
                )
                .ok_or_else(|| issue(f, E::Domain))?;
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
                    "numeric" => {
                        matches!(t,T::Number(D::Int|D::Rational|D::Real,u) if u.0.is_empty())
                    }
                    "int" if p.parts().any(|x| x.token_kind() == Some(Token::Const)) => {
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
                            T::Axis(Axis::Labels(list)) => {
                                list.iter().all(|b| *b.dimension == dimension)
                            }
                            _ => false,
                        }
                    }
                };
                if !ok {
                    return Err(issue(p, E::TypeMismatch));
                }
            } else if matches!(t, T::Unit(_) | T::Axis(_) | T::Pattern(_)) {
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
    pub fn instantiate(&mut self, id: &Symbol, mut args: Vec<T>, origin: Node<'_>) -> Checked<T> {
        let n = self
            .index
            .node(id)
            .ok_or_else(|| issue(origin, E::Unknown))?;
        let m = &id.module;
        let env = self.parameters(m, n, &mut args)?;
        let key = (id.clone(), args);
        if let Some(t) = self.instances.get(&key) {
            return Ok(t.clone());
        }
        let result = match n.kind() {
            K::Alias | K::Quantity => {
                let t = self.resolve(
                    m,
                    n.child(K::Type).ok_or_else(|| issue(n, E::Missing))?,
                    &env,
                )?;
                if n.kind() == K::Quantity
                    && !matches!(t, T::Number(D::Int | D::Rational | D::Real, _))
                {
                    return Err(issue(n, E::TypeMismatch));
                }
                t
            }
            K::Axis => {
                let mut unique = BTreeSet::new();
                let mut labels = vec![];
                for a in n.parts().filter(|n| n.kind() == K::Type) {
                    let T::Unit(u) = self.resolve(m, a, &env)? else {
                        return Err(issue(a, E::TypeMismatch));
                    };
                    if !unique.insert(u.clone()) {
                        return Err(issue(a, E::Duplicate));
                    }
                    if labels
                        .first()
                        .is_some_and(|prev: &Basis| prev.dimension != u.dimension)
                    {
                        return Err(issue(a, E::TypeMismatch));
                    }
                    labels.push(u)
                }
                T::Axis(Axis::Labels(labels.into()))
            }
            K::Unit => {
                let dim = n.child(K::Path).ok_or_else(|| issue(n, E::Missing))?;
                let symbol = self
                    .index
                    .resolve(m, &path(dim))
                    .ok_or_else(|| issue(dim, E::Unknown))?;
                if self
                    .index
                    .node(&symbol)
                    .is_none_or(|d| d.kind() != K::Dimension)
                {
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
            K::Nominal | K::Opaque | K::Event => {
                T::Nominal(Arc::from(id.qualified()), key.1.clone().into())
            }
            _ => return Err(issue(origin, E::TypeMismatch)),
        };
        self.instances.insert(key, result.clone());
        Ok(result)
    }
}

//! Bind declarative simulation experiments. Constructor names are contextual
//! to deployment bindings. Ordinary function calls retain their usual scope.
use crate::{
    Index, Types,
    index::{issue, path},
    routine::{expr, is_expr, marker},
};
use millrace_diagnostics::{Issue, IssueKind as E};
use millrace_numerics::Rational;
use millrace_symbols::{Basis, Type};
use millrace_syntax::{Kind as K, SyntaxNode as Node, TokenKind as T};
use std::collections::BTreeMap;

type Checked<T> = Result<T, Issue>;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Form {
    Run,
    Policy,
}

pub fn form(root: Node<'_>) -> Option<Form> {
    if root.kind() != K::Experiment {
        return None;
    }

    for n in root.parts() {
        match n.kind() {
            K::Binding if n.child(K::Path).is_some_and(|p| path(p) == "calendar") => return Some(Form::Run),
            K::Record if marker(n, T::Assign) => return Some(Form::Run),
            K::Intervention if marker(n, T::Assign) => return Some(Form::Policy),
            K::Substitution => return Some(Form::Policy),
            _ => {}
        }
    }

    None
}

pub struct Definition<'a> {
    pub reference: Node<'a>,
    pub bindings: BTreeMap<String, Value<'a>>,
    pub substitutions: BTreeMap<String, Node<'a>>,
    pub records: BTreeMap<String, Value<'a>>,
}

pub fn bind(root: Node<'_>, expected: Form) -> Checked<Definition<'_>> {
    if form(root) != Some(expected) {
        return Err(issue(root, E::TypeMismatch));
    }

    let mut reference = None;
    let mut bindings = BTreeMap::new();
    let mut records = BTreeMap::new();
    let mut substitutions = BTreeMap::new();

    for member in root.parts().filter(|n| !n.kind().token()) {
        let target = member.child(K::Path).ok_or_else(|| issue(member, E::Unsupported))?;

        let table = match (expected, member.kind()) {
            (_, K::Import) if reference.is_none() => {
                reference = Some(target);
                continue;
            }
            (Form::Run, K::Binding) => &mut bindings,
            (Form::Run, K::Record) if marker(member, T::Assign) => &mut records,
            (Form::Policy, K::Intervention) if marker(member, T::Assign) => &mut bindings,
            (Form::Policy, K::Substitution) => {
                let value = member
                    .parts()
                    .filter(|n| n.kind() == K::Path)
                    .nth(1)
                    .ok_or_else(|| issue(member, E::Missing))?;

                if substitutions.insert(path(target), value).is_some() {
                    return Err(issue(target, E::Duplicate));
                }

                continue;
            }
            _ => return Err(issue(member, E::Unsupported)),
        };

        if table.insert(path(target), Value(expr(member)?)).is_some() {
            return Err(issue(target, E::Duplicate));
        }
    }

    Ok(Definition {
        reference: reference.ok_or_else(|| issue(root, E::Missing))?,
        bindings,
        records,
        substitutions,
    })
}

pub fn reference(n: Node<'_>) -> String {
    path(n)
}

#[derive(Clone, Copy)]
pub struct Value<'a>(pub Node<'a>);

impl<'a> Value<'a> {
    fn atom(self, allowed: &[K]) -> Checked<Node<'a>> {
        let mut parts = self.0.parts();

        if self.0.kind() == K::Postfix
            && let Some(n) = parts.next()
            && allowed.contains(&n.kind())
            && parts.next().is_none()
        {
            return Ok(n);
        }

        Err(issue(self.0, E::TypeMismatch))
    }

    pub fn path(self) -> Checked<String> {
        let mut parts = self.0.parts();

        if self.0.kind() != K::Postfix
            || parts.next().is_none_or(|n| n.kind() != K::Identifier)
            || parts.any(|n| n.kind() != K::Member)
        {
            return Err(issue(self.0, E::TypeMismatch));
        }

        Ok(path(self.0))
    }

    pub fn number(self, scale: u8) -> Checked<i64> {
        let n = self.atom(&[K::Integer, K::Decimal])?;

        Rational::from_decimal(n.text(), scale.into())
            .and_then(Rational::as_integer)
            .ok_or_else(|| issue(n, E::LiteralScale))
    }

    pub fn integer<N: std::str::FromStr>(self) -> Checked<N> {
        let n = self.atom(&[K::Integer])?;

        n.text().replace('_', "").parse().map_err(|_| issue(n, E::Domain))
    }

    pub fn minute(self) -> Checked<u64> {
        let clock = self.atom(&[K::Clock])?;

        let (h, m) = clock.text().split_once(':').ok_or_else(|| issue(clock, E::Domain))?;

        let part = |s: &str| s.parse::<u64>().map_err(|_| issue(clock, E::Domain));

        Ok(part(h)? * 60 + part(m)?)
    }

    pub fn elements(self) -> Checked<impl Iterator<Item = Self>> {
        Ok(self.atom(&[K::Sequence])?.parts().filter(|n| is_expr(*n)).map(Value))
    }

    pub fn call(self) -> Checked<Call<'a>> {
        let mut parts = self.0.parts();
        let err = || issue(self.0, E::InvalidCall);
        let head = parts.next().ok_or_else(err)?;
        let args = parts.next().ok_or_else(err)?;

        if self.0.kind() != K::Postfix
            || head.kind() != K::Identifier
            || args.kind() != K::Arguments
            || parts.next().is_some()
        {
            return Err(err());
        }

        let mut fields = BTreeMap::new();

        for arg in args.parts().filter(|n| n.kind() == K::Argument) {
            let name = arg.child(K::Identifier).map_or("", |n| n.text());

            if fields.insert(name, Value(expr(arg)?)).is_some() {
                return Err(issue(arg, E::Duplicate));
            }
        }

        Ok(Call { name: head.text(), site: self.0, fields })
    }
}

pub struct Call<'a> {
    pub name: &'a str,
    pub site: Node<'a>,
    fields: BTreeMap<&'a str, Value<'a>>,
}

impl<'a> Call<'a> {
    pub fn get(&self, field: &str) -> Checked<Value<'a>> {
        self.fields.get(field).copied().ok_or_else(|| issue(self.site, E::Missing))
    }

    pub fn take(&mut self, field: &str) -> Checked<Value<'a>> {
        self.optional(field).ok_or_else(|| issue(self.site, E::Missing))
    }

    pub fn optional(&mut self, field: &str) -> Option<Value<'a>> {
        self.fields.remove(field)
    }

    pub fn finish(self) -> Checked<()> {
        if let Some(value) = self.fields.values().next() {
            return Err(issue(value.0, E::InvalidCall));
        }

        Ok(())
    }
}

pub fn unit(index: &Index, module: &str, name: &str, site: Node<'_>, dimension: &str) -> Checked<Basis> {
    let id = index.resolve(module, name).ok_or_else(|| issue(site, E::Unknown))?;
    let ty = Types::new(index).instantiate(&id, vec![], site)?;

    match ty {
        Type::Unit(basis) if &*basis.dimension == dimension => Ok(basis),
        _ => Err(issue(site, E::TypeMismatch)),
    }
}

//! A dynamic experiment selects committed paths only. Never compile an
//! arbitrary expression into a new economic activation just to sample it.
use crate::{
    Index,
    index::{issue, path},
    routine::{
        expr, marker,
        model::{activation::duration, creation::provider_call},
    },
};
use millrace_diagnostics::{Issue, IssueKind as E};
use millrace_model_ir::economy::{ActorIr, Argument};
use millrace_syntax::{Kind as K, SyntaxNode as Node, TokenKind as Token};
use std::collections::BTreeSet;

pub fn scheduled(n: Node<'_>) -> bool {
    n.kind() == K::Experiment && n.parts().any(|r| r.kind() == K::Record && marker(r, Token::Every))
}

pub struct Records<'a> {
    pub scenario: String,
    pub nanos: u128,
    pub records: Vec<(String, Node<'a>)>,
}

pub fn records(root: Node<'_>) -> Result<Records<'_>, Issue> {
    if !scheduled(root) {
        return Err(issue(root, E::Unsupported));
    }

    let mut scenario = None;
    let mut records = vec![];
    let mut unique = BTreeSet::new();
    let mut nanos = None;

    for n in root.parts().filter(|n| !n.kind().token()) {
        match n.kind() {
            K::Import if scenario.is_none() => scenario = n.child(K::Path).map(path),
            K::Record if marker(n, Token::Every) => {
                let d = duration(n, 0)?;
                let width = u128::from(d.amount) * u128::from(d.nanos);

                if width == 0 || nanos.replace(width).is_some_and(|p| p != width) {
                    return Err(issue(n, E::Domain));
                }

                let key = path(n.child(K::Path).ok_or_else(|| issue(n, E::Missing))?);

                if !unique.insert(key.clone()) {
                    return Err(issue(n, E::Duplicate));
                }

                records.push((key, n));
            }
            _ => return Err(issue(n, E::Unsupported)),
        }
    }

    Ok(Records {
        scenario: scenario.ok_or_else(|| issue(root, E::Missing))?,
        nanos: nanos.ok_or_else(|| issue(root, E::Missing))?,
        records,
    })
}

pub enum Projection {
    Balance(String),
    State(String),
}

pub fn resolve(index: &Index, actor: &ActorIr, tail: &str, site: Node<'_>) -> Result<Projection, Issue> {
    if actor.resources.contains_key(tail) {
        return Ok(Projection::Balance(tail.into()));
    }

    let unknown = || issue(site, E::Unknown);

    let (key, member) = tail.split_once('.').ok_or_else(unknown)?;

    let role = actor.roles.get(key).ok_or_else(unknown)?;
    let root = index.node(&role.mechanism).ok_or_else(unknown)?;

    let field = root
        .parts()
        .find(|f| matches!(f.kind(), K::State | K::Output) && f.name().is_some_and(|n| n.text() == member))
        .ok_or_else(unknown)?;

    if field.kind() == K::State {
        return Ok(Projection::State(tail.into()));
    }

    if let Some(("posted", arg)) = provider_call(index, &role.mechanism.module, expr(field)?)
        && let Some(port) = expr(arg)?.name()
        && let Some((Argument::Handle(resource), _)) = role.arguments.get(port.text())
    {
        return Ok(Projection::Balance(resource.clone()));
    }

    Err(issue(site, E::Unsupported))
}
